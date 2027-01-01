# Meetings

The **...** menu in the header of a finished meeting has what can be done with it later.

## Microphone

A recording takes the microphone of **Settings > Sound**. If that is the one of the system, the stars under **Microphones** there count too (macOS): the first microphone with a star that is there is used, also after the current one was disconnected. One that is crossed out is not offered in the settings and the menu bar, and is used only if there is no other. The microphone of a closed Mac is off, so another one that is connected is used then. The start page, the menu bar and the settings show the name of the microphone that the stars choose.

**Test microphone** in the same settings, and at the first start of Tandem, shows the wave of the chosen microphone and says whether a voice is heard. At the first start it begins when you allow the microphone there. The microphone is on only during the test, which ends after a minute by itself. Nothing is recorded or kept. It tests one microphone at a time: opening all of them would switch Bluetooth headphones to the sound of a phone call.

## Folder of the recordings

**Settings > Recording > Recordings folder** shows where new meetings are saved, at first `tandem-recordings` in the Movies folder, on Windows in the folder for music and on Linux in the one for documents. If you have a folder `meetily-recordings` there, from the time when the app was called Meetily, it is used instead, also if another app on this Mac uses it. Every meeting has a folder of its own there. **Change...** chooses another place, also for imports. Older meetings stay where they are and work as before. Tandem refuses a folder that it cannot write to.

If the folder is not there when a recording starts, for example on a disk that is not connected, the recording goes to the usual folder, and if that fails too, to the data folder of Tandem. If the disk gets full during a recording, the sound is kept in the memory, and Tandem tries again every 30 seconds. In all these cases the recording window and Tandem itself say so at once. If there is still no space at the stop, the end of the sound is missing, and Tandem says that too. An import goes to the same places, but without a message.

### If the sound is still in parts

While something is recorded, its sound is saved in parts of half a minute, in the hidden folder `.checkpoints` in the folder of the meeting. After the stop Tandem puts them together into `audio.mp4`. That needs the room of the whole recording once more, about 86 MB for an hour, so it can fail if the disk is nearly full.

The meeting is saved with its text then, and a message says that the parts are kept. Make room on the disk and open the meeting: Tandem tries again every time, by itself, and the player appears when the sound is whole. It does not try while something is recorded, or while this meeting is being transcribed. Until then **Retranscribe...** and **Identify speakers...** say that the sound is still in parts.

If it does not help to make room, a part is damaged or missing. Tandem does not join the others then, because everything after it would no longer be at the time of its text. **Open recording folder** in the menu of the meeting shows the folder, and in the Finder Command+Shift+Period shows the hidden ones. The files in `.checkpoints` can be played one by one, in the order of their numbers.

Only the last part can be left out: a power failure can cut it off. The others are joined then, and a message says that the end is missing. What is left of it is in the folder of the meeting, in `end-of-the-sound.mp4`. Some programs can perhaps still play a few seconds of it.

Tandem deletes parts only when all of their sound is in `audio.mp4`.

## Folder with all data

Everything else is in one folder: the meetings and transcripts, the [samples of voices](SPEAKERS.md#samples), the dictations with their sound, the modes, the vocabulary, the settings, the models and the logs. At first it is `~/Library/Application Support/io.github.gaivoronsky.tandem`. On macOS **Settings > Application > Meetings and transcripts > Change...** moves it, for example to a disk with more room.

- You choose a folder, and the data gets a folder `Tandem` in it. Data in a folder `Meetily`, as it was called before, is found too and stays there. Tandem says what will happen and how large the data is. Nothing changes before you confirm.
- Tandem restarts, copies everything and checks the copy: every file with its size, and the whole database. Only then it uses the new folder. With much data this takes some minutes, and a message shows how far it is.
- **The old folder is not deleted.** It stays where it was, with “old data” and the day in its name. Tandem tells you where it is, in a message and in the settings. When you have seen that everything is there, put it into the Trash. What you delete in Tandem after the move is still in the old folder until then, also the voices of people.
- If something fails, or if the Mac has no power in the middle of it, everything stays as it was, and Tandem says why.
- Claude and commands in a terminal can use the data too. If one of them does it at that moment, Tandem waits a little, and then leaves the data where it is and says so. Close the other program and try again.
- **Move back...** brings the data to the usual folder in the same way.

Tandem does not take every folder, and says why:

- One that is synchronised by iCloud Drive, Dropbox, OneDrive, Google Drive, Syncthing or another service that Tandem knows. Such a service copies the database while Tandem writes into it, and that damages it.
- One on another computer or in the network, and disks that do not have the format APFS or Mac OS Extended. The database is not safe there.
- One without enough room, one that Tandem cannot write to, and one that is a part of the data.

macOS ignores on most disks from outside who owns a file. Then every user of this Mac can read and change the data there, and Tandem says so before the move. To prevent that, select the disk in the Finder, choose **File > Get Info**, and turn off **Ignore ownership on this volume** first. Tandem also says so if other users can change a folder around the data, or read a folder with data that is there already.

If the folder has data of Tandem already, for example because you have chosen it before, you can use that data instead. It is read and checked first. The two are never put together: what you have now stays in its own folder, and you can go back to it by choosing that folder. If its name has to change, it gets “other data” and the day, because there is no copy of it. A folder with “old data” or “other data” in its name loses these words when you use it again. To get to a folder in `~/Library`, press Command+Shift+G in the window that asks for the folder.

In this way another Mac can use the folder on a disk too. Keep Tandem at the same version there: when a newer one has opened the data, an older one cannot read it, and asks you to update it. The recordings and the API keys stay on the first Mac.

### Meetings of another app

An app sees only its own data folder, which has the identifier of the app as its name. The original [Meetily](https://github.com/Zackriya-Solutions/meetily) has `com.meetily.ai`, and so has a Tandem that was built before version 0.6. On a Mac Tandem can go on with a copy of its meetings:

1. Quit the other app, also in the menu bar.
2. In the Finder choose **Go > Go to Folder...** and enter `~/Library/Application Support`. Select the folder `com.meetily.ai`, and choose **File > Duplicate**. If its data was moved to another disk, duplicate the folder there instead.
3. In Tandem open **Settings > Application > Meetings and transcripts > Change...** and choose the copy. Command+Shift+G leads to its folder there. Tandem checks it, says how many meetings it has, and restarts with it.
4. **Move back...** brings the data into the usual folder of Tandem. The copy has “old data” in its name then. Put it into the Trash when you have seen that everything is there.

- The other app keeps its folder and works as before. What you record from then on is only in the app that has recorded it.
- Tandem refuses the folder of the other app itself. It changes a database when it opens it, and the other app could not read it any more.
- The recordings are not copied. Both apps play the same files, so keep them, also the folder `recordings` in the data folder of the other app if there is one.
- API keys of the original app come with the copy, because they are in its database. Those of another Tandem are in the keychain for that app only, so enter them again.
- Meetings that you already have in Tandem are not put together with the others. They stay in a folder with “other data” in its name.
- macOS asks for the permissions of Tandem, whatever the other app may do. Opening at login, the command in the terminal, the coding agents and Claude have to be switched on in Tandem too.

Both apps can stay on one Mac. They share the [templates of summaries](#templates-of-summaries) and the settings of the notifications. If two of them have dictation, give them different [keys](DICTATION.md#keys), because both hear the same ones. What one has switched on in other programs stays with it: Tandem does not take over opening at login, the command `tandem` or the plugin of a coding agent from an app that is still there, and says which one has it.

### If the disk is not connected

Quit Tandem before you unplug the disk. If the folder is not there when Tandem starts, it asks:

- **Try Again**, when the disk is connected. Tandem also goes on by itself when it finds the folder.
- **Quit** changes nothing.
- **Use the Usual Folder** begins with a new, empty one on this Mac, and with the first setup. Your meetings stay on the disk. When it is there again, finish the setup and choose its folder in the settings to go back.

The same question comes if the folder is empty, if macOS does not open it, if nothing can be written there, or if a newer Tandem has changed the data. Claude and the commands in a terminal say too why there is no data. macOS can ask once whether they may open files on the disk.

### What does not move

- The recordings of meetings, which have [their own folder](#folder-of-the-recordings).
- The [API keys](DICTATION.md#api-keys), which are in the keychain.
- The [templates of summaries](#templates-of-summaries) and the settings of the notifications. They are in the folder `Meetily` in `~/Library/Application Support`.
- What macOS keeps for the window, such as the light or dark theme.

FileVault protects the disk of the Mac, not another one. Encrypt that one in the Finder if somebody else could get it, and see whether your backup includes it.

### If the meetings do not open

If the database with your meetings does not open when Tandem starts, a message says why, and in which folder it is. On a Mac nothing else begins until it is open, so no recording is started that could not be saved.

- **Another version of Tandem has changed it.** That happens if you go back to an older version. Install the latest one.
- **The disk is full.** Make room.
- **Another program is using it**, or its folder has other permissions now.
- **It is damaged.** If you have a backup, quit Tandem, give the folder another name, and put the one from the backup in its place. Keep the renamed one: the sound of your dictations and everything newer than the backup is in it. Most recordings also have their sound and text in the [folder of the recordings](#folder-of-the-recordings).

If that happens after an [update](UPDATES.md#the-copy-of-the-database), the message also names the copy that Tandem has made before it.

**Try Again** opens it as soon as the reason is gone. **Show in Finder** shows the file. On Windows and Linux there is only **Quit**: open Tandem again then.

## Sound of a meeting

`audio.mp4` in the folder of the meeting has your microphone and the sound of the computer mixed into one. That is what players play, in both ears.

If both were heard, as in a call, the file has a second track with the microphone on the left and the computer on the right. Tandem uses it to [tell you from the others](SPEAKERS.md#you-and-the-others-in-a-call), and to write down both sides when you speak at the same time. Players do not play it by themselves; some of them, and programs for editing sound, let you choose it. It makes the recording of a call about a third larger, 115 instead of 86 MB for an hour. Whoever gets the file gets this track too, and can hear in it what you said while others were louder. Without a call the file has only the mixed sound, unless it was recovered after a crash or [put together later](#if-the-sound-is-still-in-parts).

Your voice gets the usual loudness in the recording, also if you speak quietly or far from the microphone. The noise of a quiet room stays quiet.

## While something is recorded

**Home** shows the recording in the whole window, and the sidebar is hidden.

- **At the top** are **Minimize**, the template of the next summary, the time with a wave of the voices, and the buttons that discard, pause and stop the recording. The last button brings the sidebar back until this recording is over. The template is the one of **Settings > Summary > Template**, so a choice here also counts for later meetings.
- **On the left** you type the title and your [notes](#your-notes). Each line of the notes shows when you began it. A title that you type stays: neither the [calendar](CALLS.md#calendar) nor a summary replaces it. If the recording [continues a meeting](#continue-a-meeting), the title of that meeting is there and cannot be changed. Below the notes is the name of the microphone, or **Microphone silent** if it has sent nothing for 10 seconds (macOS).
- **On the right** is the live text. The buttons above it copy the text and show the chosen language, which can only be changed after the recording. The second one is missing if the model decides about the language itself.
- **At the lower edge** is a thin strip of light, blue while you speak and green while the others do. The wave has these colors too. In a pause the light goes out.

**Pause** turns the microphone and the sound of the computer off, and the orange dot of macOS goes. **Resume** turns them on again. That takes a moment, over Bluetooth a second or more, and what is said until then is not in the recording. If the microphone is not there any more, the recording goes on with another one, and Tandem says so. If there is no other one, Tandem says that too and keeps trying. On Windows and Linux both stay on during a pause, but nothing of them is kept.

On a Mac the small [recording window](RECORDING_WINDOW.md#while-tandem-is-in-front) shows the recording as soon as you go to another program, unless its style is **None**.

## After the stop

If you see the recording when it stops, its words sink into the light. The light tells what is done with the meeting, and the more is done, the higher it is:

| It says | What is done |
| --- | --- |
| **Writing the text** | The meeting is saved, or its text is [written once more](#the-text-of-a-recording) |
| **Waiting for the meeting before** | The work on another meeting has to end first |
| **Telling the voices apart** | The [speakers](SPEAKERS.md#automatically-after-a-recording) are looked for |
| **Recognizing people**, **This sounds like Anna** | Their voices are compared with [those that Tandem remembers](SPEAKERS.md#voices) |
| The name of a company | The sound goes to [the company that writes your meetings](#let-a-company-write-every-meeting). The button below it stops that |
| **Writing the summary** | The automatic summary is written |

When everything is ready, the light fills the window for a moment, and the meeting comes out of it. If a summary was written, it is open beside the text.

- **Show the text** ends the waiting: you see the text of the recording, and the meeting as soon as it is saved. The work goes on, and a thin strip of light at the lower edge stays until it is done. Every open meeting has this strip while the text or the speakers of a new recording are worked on, and while a summary is written that you do not [wait for](#the-page-of-a-meeting).
- If a recording stops while another page is open or Tandem is hidden, the meeting opens with the text of the recording as soon as it is saved.
- The light never hides that something has failed: the page or a message says why.
- In Low Power Mode of the Mac the text and the speakers take several times as long, and need a small part of the energy. The same goes for imports and for [Retranscribe...](#retranscribe), but not for the text of a Whisper model. The work is fast again as soon as you switch the mode off.

If the system is set to reduce motion, the light stands still, and the meeting is there at once when it is ready.

## The text of a recording

While something is recorded, its text comes phrase by phrase. A long phrase is written as soon as it is over. After a short one Tandem waits about two seconds for the next words, because models often do not understand a single “yes” alone. In a call it does not wait when the other side answers. To save battery, a Mac takes up to half a second longer for a phrase than it could, unless the next one waits already or the recording has stopped.

After the stop the text is written once more, from the whole recording and on your computer: the model finds words there that it has missed in the phrases. Until it is ready, **Show the text** [shows](#after-the-stop) the text of the recording, which the new one replaces.

- With a TinyASR model this is done after every recording. It takes a second or two for a minute of sound. The other models take longer and miss less in the phrases, so with them it is done only if the recording has no text at all.
- The text of the recording stays if the new one has clearly less in it, if you select **Skip** above it, or if something fails.
- What was said in a part of the sound that is lost, for example after a power failure, stays in the text, because no model can hear it any more. Only a phrase that is cut off there is written up to the cut. This is the same when you [retranscribe](#retranscribe) a meeting. For meetings from versions up to 0.6.0 Tandem cannot tell what is lost, and a new text takes the place of all.
- It needs **Settings > Recording > Save audio recordings**. Nothing is sent.
- An automatic summary waits for the new text. A new recording interrupts the work, which begins again afterwards. What is not finished when you quit Tandem is not continued.
- If [speakers are identified](SPEAKERS.md#automatically-after-a-recording) after every recording, or if [a company](#let-a-company-write-every-meeting) writes the text, that takes the place of this.

If it is still wrong, [Retranscribe...](#retranscribe) can use another model or language.

## The page of a meeting

A finished meeting opens with its transcript. Only when it comes [out of the light](#after-the-stop) with a new summary, that is open too. **Summary**, **Notes** and [**Tasks**](TASKS.md#in-a-meeting) at the top open the rest beside it, or in its place if the window is narrow. The same button or the cross closes it again. You can move the line between the two, and the next meeting keeps the width.

**If a meeting has no summary yet, a click on Summary writes one.** The model of **Settings > Summary** gets the transcript and your notes then. Point at the button to read which one that is. The light says **Writing the summary**, as after a recording, and when it is ready the meeting comes out of the light with the summary open.

- **Show the text** brings you back to the meeting while the summary is written. Another click on **Summary** shows how it goes, with **Stop**.
- If it cannot be written, the summary opens with the reason and **Try again**. If you have not chosen a model yet, it leads to the settings.
- If you go to another program meanwhile, the summary is open when you come back.
- While something is recorded, and while [a company](#let-a-company-write-every-meeting) gets the sound of this meeting, the page stays, and the summary opens beside it at once.

If a summary is written while it is not open, its button shows that, and a message says when it is ready. A dot on the button means that something needs you: changes that are not saved, a summary that could not be written, or one about the first part of a [continued meeting](#continue-a-meeting) only. Point at the button to read it.

After a summary Tandem looks for the [tasks](TASKS.md) that people have agreed on: who does what until when. The summary does not wait for that, and nothing opens when it is done. They appear in the summary, and **Tasks** shows the number of the open ones.

If you quit Tandem while a summary is being written, it is not continued. The meeting says so at the next start, and you can have it written again. A summary from before is still there.

### The summary

It is one screen long: a sentence that says what came out of the meeting, then the tasks, a few facts, and what is still open. If you want more, choose another [template](#templates-of-summaries), for example **Detailed notes**.

- **The time at the right of a fact** is that of the line where it was said. Click it to see this line in the transcript. If the meeting has got another text since then, it leads to the nearest line.
- **The tasks** are the same as under **Tasks**: at most five that are still open, first yours and then those of the others, by day. You can tick them off, and click the text or the day to change it. **All**, with the number of the open ones, shows all of them. If nobody has looked for them yet, there is **Find tasks**, unless the search is turned off in the settings. They are not a part of the text, so they are always as they are now. In an e-mail they stand above it.
- **To change the text**, click it and write. Nothing is saved before you select **Save**. While you write in a fact, its time stands behind it in brackets, and you can change it there or delete it.
- **Copy summary** takes the text without the times of the facts, with the open tasks after its first paragraph. [Not every task](#share-and-save) is in it.

Summaries from earlier versions of Tandem stay as they are, also with their tables. **Regenerate** writes a short one, and the old one is in the [earlier summaries](#earlier-summaries) then.

## Program of a call

On macOS a meeting shows the program in which its call was held, for example Zoom, with its icon: in the lists, in the search and at the top of its page. Tandem finds it by itself during every recording, also with **Do nothing** for **When a call starts**, and in apps with **Never for ...**. It uses the same check as for [offers to record calls](CALLS.md#what-counts-as-a-call), which needs macOS 14.2 or later.

- If there were calls in several programs, it is the one that had them for the longest time. A voice message does not count, and neither does what happens while the recording is paused.
- Tandem only notices programs that use the microphone. If you only listen, for example to a webinar, the meeting shows none.
- A recording without a call shows none. Imported meetings and those of older versions of Tandem have none either, because nobody can find it out later.
- For a call in a browser it is the browser: Tandem cannot see which site it was.
- A [continued meeting](#continue-a-meeting) keeps the program of its first part. If that had none, it gets the one of the second part.
- Only the name and the identifier of the program are kept, never the title of a window or an address. They are in the database and in the file `metadata.json` in the folder of the recording. **Share...**, **Open in** and **Save as Markdown...** leave them out, and Claude does not get them.

## Listen to a meeting

A finished meeting with a recording has a player at the bottom of its page. A click or a drag on the wave goes to another place. With the keyboard the arrow keys go 5 seconds back and forth, and Page Up and Page Down 30 seconds. The button at its end changes the speed: 1x, 1.25x, 1.5x, 2x and back. The next meeting has the same speed.

A click on the time of a line in the transcript plays from there, and the line that is heard is marked. The transcript does not scroll by itself, so you can read another part meanwhile.

- Only one sound plays in Tandem at a time. A dictation, a recording that begins, or leaving the meeting stops it. If you start it again during a recording with the sound of the computer, that recording has it too.
- The first time, Tandem listens to the whole recording for the wave. This takes some seconds for a long meeting, and until then the lines are short. You can play it already. The wave is kept in the hidden file `.wave.json` in the folder of the meeting, and made again when the recording changes.
- There is no player if a meeting has no sound, if its file is gone or its disk is not connected, as long as the sound is [still in parts](#if-the-sound-is-still-in-parts), and while the meeting is [continued](#continue-a-meeting).
- macOS cannot play some imported formats, such as `.mkv` and `.wma`, and `.webm` only up to 16 MB. The player says so then. Everything else works with them.

## Screen and sleep

The Mac does not go to sleep by itself during a recording, except while it is paused. The screen can still turn off and lock itself; the recording goes on then. If you want to read along in a long meeting, turn on **Settings > Application > Keep the screen on**. It is off by default because it uses more battery, and it also works for a recording that runs already. Closing the lid or choosing **Sleep** still interrupts a recording.

## Notifications

**Settings > Application > Notifications** tells when a recording starts and when it ends, wherever you have started or stopped it. It is off by default. The end is told right after a stop, and the last words are written and the meeting is saved after that. If the sound ends because of a problem, the notification comes only when the recording is stopped.

They do not remind you to tell the others. **Settings > Recording > Remind me to inform participants** does that in the window of Tandem.

On a Mac the second notification takes the place of the first, and if you discard the recording, the first one goes. They make no sound. A click opens Tandem. macOS asks whether Tandem may show notifications when you switch this on, or at the next start of Tandem if it was on before. If you have refused that, or have turned off the banners of Tandem, the setting says so, and you can change it in **System Settings > Notifications**.

## Quit during a recording

If you quit Tandem while a meeting is recorded, it asks first. **Save and Quit** stops the recording, waits until the meeting is saved and quits then. **Keep Recording** changes nothing. This is the same for **Quit** in the menu bar, Command+Q, the Dock and the end of your session; macOS says then that Tandem has interrupted the logout, so log out again after it has quit. While a meeting is being saved or a recording is discarded, there is no question, and Tandem quits when it is ready. If the meeting or its sound cannot be saved, Tandem stays open and says so.

If Tandem is ended in another way, it still puts the end of the sound into the files of the recording, and the next start offers to recover the meeting. After a crash or a power failure up to 30 seconds of the sound can be missing. If the sound cannot be put together, the meeting is recovered with its text, and [the parts stay](#if-the-sound-is-still-in-parts). A recording that is a meeting already is not offered, and it never becomes a second one.

**Stop** does not ask: a recording that was stopped too early can be continued. The button with the bin next to **Pause** discards a recording, as **Cancel** in the [recording window](RECORDING_WINDOW.md#discard-a-recording) does.

## Continue a meeting

**Continue recording** is for a call that goes on after a break, or a recording that was stopped too early. It starts an ordinary recording. When that is stopped, its sound and its text are added to the end of the meeting, and the times go on where the first part ended.

- First the new part is saved as a meeting of its own, and only then the two are joined. If that fails, for example because the old meeting was deleted meanwhile, both stay as they are, and a message says so.
- The sound of the first part from before, and the folder of the new part, go to the Trash of macOS. On other systems they stay in their folders.
- If **Identify speakers after recording** is on, the speakers of the whole meeting are found again. A name that you have given is kept where the same speaker [is found again](SPEAKERS.md#what-a-new-transcript-keeps). The model on your computer writes the whole text then, also of a part that [a company](#let-a-company-write-every-meeting) has written. If it is off, only the text of the new part is [written once more](#the-text-of-a-recording).
- [Your notes](#your-notes) of both parts are put together, and so are the people from the [calendar](CALLS.md#calendar) and the [tasks](TASKS.md). The times of the notes go on too, so each line still leads to what was said then. You can type into the open notes of the first part meanwhile: nothing of either part is lost.
- If summaries are written by themselves, a new one covers both parts, with the template of the old one, which stays in the [earlier summaries](#earlier-summaries). The title of the meeting stays. Without automatic summaries, **Settings > Summary > Write it again after a meeting is continued** does this only for meetings that have a summary. It is off by default: a model on the internet gets the whole meeting then without a click.
- A summary that you have changed by hand is never replaced without a question. The button **Summary** gets a dot, the summary says that it is about the first part only, and **Write it again** makes a new one. This is the same if both settings are off, or if the first summary was still being written.
- One part with sound and one without cannot be joined.
- Sound that is [still in parts](#if-the-sound-is-still-in-parts) is put together first. If that fails, they stay two meetings, and a message says so.
- If only one part has the [second track](#sound-of-a-meeting), it is silent during the other part.
- If the end of the first sound was lost, for example in a power failure, there is silence in its place. So every line is still where it is heard.
- **Cancel** in the recording window discards only the new part.

## Retranscribe

**Retranscribe...** writes the text of a recording again, with another model or language, and **Identify speakers...** also finds who said what, see [SPEAKERS.md](SPEAKERS.md). Without a search for speakers the new text has the speakers of the old one, with their names. After a search a name is kept only where the same speaker is found again. [Both have limits](SPEAKERS.md#what-a-new-transcript-keeps). The old transcript stays until the new one is complete, also after **Cancel** and if something fails. The text of a running recording comes from the mixed sound, where the louder one covers the other. If a call has the [second track](#sound-of-a-meeting), the new text comes from both sounds apart, so words that were talked over come back.

### Retranscribe with a model of a company

This is done on your computer, unless you choose a model of Deepgram, ElevenLabs, OpenAI or Groq in the window. They are in the list if there is a key of yours for the company. It is the same as for [dictation](DICTATION.md#voice-models), and is entered there, as the voice model of a mode.

- **The sound of everybody in the meeting leaves your computer then**, not only yours, and goes to that company. The window names it before you start. You may have to ask the others first. The title, the names and your notes are not sent. What the company does with the sound is in its own terms. Deepgram would keep it and train its models with it, so Tandem asks for the opposite with every request. Deepgram can charge more for that.
- It is only for this one meeting. The next time, the window has the model of your settings again. If a company is to write all of them, [choose that in the settings](#let-a-company-write-every-meeting). The live text and imports always stay on your computer.
- Silence is left out, and the rest is sent in pieces of up to 10 minutes that end in a pause. OpenAI does not tell when the words were said, so it gets every remark alone, which takes longer.
- Who has spoken is found on your computer, as always.
- If the company is not reached, does not accept the key or does not know the language, the model that was chosen before writes the whole text on your computer, and a message says so. If that one cannot do it either, for example because it does not know the language, the old transcript stays.

### Let a company write every meeting

**Settings > Recording > After the recording, write it with** has **The model on this computer** at first, which sends nothing, see [The text of a recording](#the-text-of-a-recording). If you choose the model of a company there, the sound of every meeting is sent to it when the recording stops, with your key there, which costs you money. **This is the sound of everybody in every meeting, without another question.** What is said [above](#retranscribe-with-a-model-of-a-company) about companies is true here too.

- The [light after the stop](#after-the-stop) names the company, and so does the page of the meeting. The sound is sent about ten seconds after the recording is saved, and until then nothing is sent if you select **Do not send**. **Cancel** also works later, but what the company has got by then is paid. In both cases the text of the recording stays.
- Only recordings that begin after the choice are sent. If you change it during a recording, that one is not sent to anybody. If you go back to the model on this computer while a company is still writing, nothing more is sent.
- Never sent are imported meetings, those that were recovered after a crash, and a meeting that you [continue](#continue-a-meeting): its first part can be older than the choice. **Retranscribe...** does that by hand. A meeting without words, or with less than five seconds of speech, is not sent either.
- If the company fails or there is no key, the text of the recording stays, and a message says so. It is not tried again by itself.
- If **Identify speakers after recording** is on, both are done in one go: who has spoken is found on your computer, and the company writes the words. If it fails, or you do not send the sound, the speakers are identified on your computer alone, as without a company.
- An automatic summary waits for the text of the company.
- A new recording interrupts the preparation, which begins again afterwards. When the first part of the sound has been sent, it goes on during the recording instead, so that nothing is paid twice.
- What is not finished when you quit Tandem is not continued.

## Your notes

While something is recorded, there is room for your own notes [on the left](#while-something-is-recorded). The meeting gets them and the title above them when it is saved, also after a crash if the recording is recovered. Later they are behind the button **Notes** on the [page of the meeting](#the-page-of-a-meeting), where they are saved while you type.

At the beginning of a line you can type what it is to be:

| You type | The line becomes |
| --- | --- |
| `- ` | An item of a list |
| `1. ` | An item with a number |
| `[] ` | A box to tick |
| `# ` | A small title |

**Tab** puts an item inside of the one above it, and **Shift+Tab** takes it out again. Enter begins the next item, and in an empty one it ends the list. If you type `- ` in front of each line by habit, it is not there twice. **Esc** leaves the text. There is nothing else to learn: no bold text, no colors, no pictures and no menus. What you paste comes in without its look, and lines in it that begin like those in the table become items and titles. A number that does not go on from the one above stays the text that you have typed or pasted.

**At the right edge of a line is the time of the recording when you began to write it**, without the pauses, as at the top of the page. In a finished meeting a click on it shows what was said then in the transcript, unless that has no times. In a narrow window the transcript takes the place of the notes for that. The time goes with its line wherever you move it, also if you cut it out and paste it in again. Only in the notes of another meeting it would lead to nothing, so a line that you copy there leaves it behind. If you divide a line, both parts have it. If you put two together, that of the upper one stays. A title has no time, and neither has what you write after the stop.

The two sheets above the notes copy them as text, without the times. Other programs also get them without the times if you copy a part by hand. The **i** beside the title says who gets your notes.

Notes from earlier versions are not changed when you open them. Lines that begin like those in the table are shown as items and titles, and everything else is the text that you have typed. If a line ends with a time in brackets, such as `[05:12]`, this is shown at the right edge.

The model that writes the summary gets the notes with the times of their lines, together with the transcript, so it knows what each of them is about. They tell it what matters to you and how names are written; what was said still comes from the transcript. The search for [tasks](TASKS.md) gets them too, and finds what you have noted as a task. They are not in the files of **Share...**, **Open in** and **Save as Markdown...**, and Claude does not get them over the [connection](CLAUDE_CONNECTION.md) or with **Discuss in Claude**. A task that is only in your notes, or that you have typed, is not there either. But a summary can mention your notes, and over the connection Claude can read the summaries and all tasks, if you allow it. If nothing was said, a summary can be written from the notes alone.

## Templates of summaries

A template says what a summary looks like. **Settings > Summary > Template** is the one for new summaries. Above a summary you can choose another one and write it again.

| Template | What you get |
| --- | --- |
| **Short notes** | One sentence, at most five facts, and what is still open. It is used if you have not chosen another one |
| **Detailed notes** | The decisions, then every topic under a heading of its own, and what is still open |
| **Standup** | For each person one line, what is next or in the way, and what concerns everybody |
| **Project status** | Where the project stands, what is late and why, risks, decisions, and what others have waited for |
| **Retrospective** | What went well, what did not, and what will be tried |
| **Client call** | What the client wants, terms and numbers, doubts, and the next contact |
| **Follow-up e-mail** | A message to the other participants |
| **Therapy session (SOAP)** | A note in four parts: subjective, objective, assessment and plan |

What a template does not say is the same for all of them: the result and not the course of the talk, no tables, and at the end of each bullet the time when it was said. The [tasks](TASKS.md) are not in the text, unless the template asks for them as the e-mail does, because Tandem looks for them by itself. If Tandem does not look for them, because you have turned off **Settings > Summary > Find tasks** or because [very little was said](#very-short-recordings), they are at the end of the text. If a template of your own asks for the times elsewhere, for example at the beginning of each paragraph, they stay there as text. The template **Action Items** of earlier versions is gone: whoever had chosen it gets **Short notes**.

**Settings > Summary > Templates** changes them and makes new ones:

- **Instructions** say what the whole text should be, for example a letter to the client. A template can consist of that alone.
- **Sections** have a heading, an instruction and a form: text, a list, a table with the columns that you name, or one line.
- A section is left out if nothing was said about it. **Keep empty sections** is for notes with a fixed form.
- **Duplicate** in the menu of a template makes a new one out of it. If you change a template that Tandem brings, **Restore the original** takes the changes back.

The model reads the template, and writes in the language of the summary. The files are in the folder `Meetily/templates` of the application data, one for each template, and can also be written [by hand](../frontend/src-tauri/templates/README.md).

## Very short recordings

If fewer than about 25 words were said and there are no notes, no summary is written by itself. A click on [**Summary**](#the-page-of-a-meeting) still writes one. Only a meeting without any text and notes has nothing to summarize.

## Earlier summaries

Every generated summary is kept. When there is more than one, a button with a clock is next to **Copy summary**. A choice there exchanges it with the current one, so nothing is lost, including changes by hand that were saved. The last 20 are kept, and they are deleted with the meeting.

## Find a meeting

The filter in the list of meetings chooses by date, length, speakers with a name, people who were invited in the [calendar](CALLS.md#calendar) and the template of the summary, also together with the search. The search looks in the titles, in what was said, and in the names of the [programs](#program-of-a-call). What one person has said in all meetings is in [**People**](SPEAKERS.md#people), with a search of its own. In a terminal, `tandem meetings` and `tandem meeting 1` show the list and the last meeting, see [DICTATION.md](DICTATION.md#command-line).

## Delete a meeting

**Delete** in the **...** menu, on the page of the meeting or in the list, takes the meeting out of Tandem: its transcript, its summaries with the earlier ones, its [tasks](TASKS.md), also those that you have written there, and your notes. This cannot be undone. What stays:

- **The folder of the recording**, with the sound and `transcripts.json`, a copy of the text with the names. If you do not want to keep it, delete it yourself. **Open recording folder** in the menu on the page of the meeting shows it, so do that first.
- **The people** who spoke in it. Whoever was in no other meeting has “no meetings” in [**People**](SPEAKERS.md#people).
- **What you have put into [Reminders](TASKS.md#reminders)** from its tasks.
- **The samples of voices** that you have saved from it. They belong to the people, and keep the title and the date of the meeting. The question before the meeting is deleted says so. You can [delete them](SPEAKERS.md#samples) on the page of each person.

## Import a transcript

**+ > Import a transcript** in the list of meetings takes a text from another program: subtitles (`.srt`, `.vtt`), a text with lines such as `[00:12] Anna: ...` or `Anna: ...`, the exports with the name and the time above each remark, and the files of **Save as Markdown...**. Sounds and videos have their own import, which also takes the screen recordings of QuickTime (`.mov`) and the voice messages of messengers (`.ogg`, `.opus`).

There is no sound, so only times and names that are in the file are known, and the meeting cannot be continued. Its date is that of the file. A name before a colon counts as a speaker if it comes more than once. Whoever has a name there is in [**People**](SPEAKERS.md#people) too.

## Share and save

**Share...** (macOS) opens the system menu with AirDrop, Mail, Messages, Notes and the other programs that take a file. **Save as Markdown...** asks for a place on the disk. The file has the title, the date, the summary as it is on the page with its times, and the transcript with times and names of speakers. After the first paragraph of the summary come the [tasks](TASKS.md) that are still open, such as `- [ ] Anna: Send the contract (2027-01-08)`. One without a name is yours, or nobody has taken it yet. Nothing leaves the Mac before you choose a program.

**Only tasks that were said in the meeting** are in a file, in **Copy summary** and in **Discuss in Claude**: those that have a line in the transcript. What is only in your notes, or what you have typed yourself, stays in Tandem. The model that finds the tasks tells what was said from what you have noted, and it can be wrong, so look through the text before you pass it on. If the summary is an e-mail to others, as with the template **Follow-up e-mail**, no tasks are added to it. Tandem recognizes it by its first line, such as `**Subject:** The launch`.

**Open in** (macOS) has the programs that open Markdown files, the usual one first. The program gets a copy that cannot be changed, because it does not stay: to write in it, save it somewhere else.

You can also drag a meeting into the Finder, a mail or a chat (macOS): by the dots next to its title, or by its row in a list of meetings. It becomes the same Markdown file, and you can change this one. A row gives the summary as it is saved.

**Discuss in Claude** (macOS) opens the Claude app with a new chat about the meeting. You read the message there and send it yourself, see [CLAUDE_SUMMARIES.md](CLAUDE_SUMMARIES.md#discuss-a-meeting-in-the-claude-app).

For **Share...** the file is written to the temporary folder of the user and replaced by the next one. The files of **Open in** and those that you drag are there too. Opening another one deletes the opened ones that are older than a day, and dragging another one those that were dragged.

## Code

| Task | File |
| --- | --- |
| The page during a recording | [RecordingHeader.tsx](../frontend/src/app/_components/RecordingHeader.tsx), [RecordingNotes.tsx](../frontend/src/app/_components/RecordingNotes.tsx), [TranscriptPanel.tsx](../frontend/src/app/_components/TranscriptPanel.tsx), and the buttons in [RecordingControls.tsx](../frontend/src/components/RecordingControls.tsx) |
| The microphone and the sound of the computer in a pause | [pause.rs](../frontend/src-tauri/src/audio/pause.rs), see [architecture.md](architecture.md#a-pause) |
| A title that is typed during a recording | [recordingTitle.ts](../frontend/src/lib/recordingTitle.ts) |
| The light after the stop | [MeetingStageContext.tsx](../frontend/src/contexts/MeetingStageContext.tsx), [MeetingLight/](../frontend/src/components/MeetingLight/), see [architecture.md](architecture.md#the-light-over-a-meeting) |
| Phrases of the live text and of a whole recording | [phrases.rs](../frontend/src-tauri/src/audio/phrases.rs), see [architecture.md](architecture.md#audio-pipeline) |
| The text that is written once more after a recording | [useRecordingStop.ts](../frontend/src/hooks/useRecordingStop.ts), [speakerQueue.ts](../frontend/src/lib/speakerQueue.ts), `has_less` in [retranscription.rs](../frontend/src-tauri/src/audio/retranscription.rs) |
| Recovery of a recording | [useTranscriptRecovery.ts](../frontend/src/hooks/useTranscriptRecovery.ts), `markRecordingSaved` in [indexedDBService.ts](../frontend/src/services/indexedDBService.ts) |
| Choice of the microphone | `automatic_microphone` in [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs), `Settings::microphone` in [settings.rs](../frontend/src-tauri/src/dictation/settings.rs) |
| Test of the microphone | [level_monitor.rs](../frontend/src-tauri/src/audio/level_monitor.rs), [MicrophoneTest.tsx](../frontend/src/components/MicrophoneTest.tsx) |
| Folder of the recordings, and what happens without it | `recording_folders` in [recording_preferences.rs](../frontend/src-tauri/src/audio/recording_preferences.rs), [recording_saver.rs](../frontend/src-tauri/src/audio/recording_saver.rs) |
| A database that does not open | [not_open.rs](../frontend/src-tauri/src/database/not_open.rs) |
| Folder with all data | [data_place/](../frontend/src-tauri/src/data_place/), [DataFolderRow.tsx](../frontend/src/components/Settings/DataFolderRow.tsx), [DataPlaceNotice.tsx](../frontend/src/components/DataPlaceNotice.tsx), see [architecture.md](architecture.md#folder-of-the-data) |
| Mixed sound and second track | [tracks.rs](../frontend/src-tauri/src/audio/tracks.rs), [incremental_saver.rs](../frontend/src-tauri/src/audio/incremental_saver.rs) |
| Retranscribing, also by a company | [retranscription.rs](../frontend/src-tauri/src/audio/retranscription.rs), [cloud.rs](../frontend/src-tauri/src/dictation/cloud.rs), [RetranscribeDialog.tsx](../frontend/src/components/MeetingDetails/RetranscribeDialog.tsx) |
| A company that writes every meeting | [companyAfterRecording.ts](../frontend/src/lib/companyAfterRecording.ts), [speakerQueue.ts](../frontend/src/lib/speakerQueue.ts), [MeetingWriterRow.tsx](../frontend/src/components/Settings/MeetingWriterRow.tsx), [SpeakerProgress.tsx](../frontend/src/components/MeetingDetails/SpeakerProgress.tsx) |
| Player, its wave and the bytes of a recording | [MeetingPlayer.tsx](../frontend/src/components/MeetingDetails/MeetingPlayer.tsx), [useMeetingSound.ts](../frontend/src/hooks/meeting-details/useMeetingSound.ts), [SoundBar.tsx](../frontend/src/components/shared/SoundBar.tsx), [usePlayer.ts](../frontend/src/hooks/usePlayer.ts), [player.rs](../frontend/src-tauri/src/audio/player.rs), see [architecture.md](architecture.md#playing-a-recording) |
| Staying awake | [awake.rs](../frontend/src-tauri/src/audio/awake.rs), [recording_manager.rs](../frontend/src-tauri/src/audio/recording_manager.rs) |
| Notifications about a recording | [notifications/](../frontend/src-tauri/src/notifications/), on a Mac with [Notices.swift](../frontend/src-tauri/recording-window/Notices.swift), and [useNotificationSettings.ts](../frontend/src/hooks/useNotificationSettings.ts) |
| Quitting during a recording | [quit.rs](../frontend/src-tauri/src/quit.rs), [Quit.swift](../frontend/src-tauri/recording-window/Quit.swift), `keep_for_recovery` in [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs) |
| Joining the sound, the text and the speakers | [join.rs](../frontend/src-tauri/src/audio/join.rs) |
| Which meeting a recording continues | [continueMeeting.ts](../frontend/src/lib/continueMeeting.ts), [useRecordingStop.ts](../frontend/src/hooks/useRecordingStop.ts) |
| Program of a call | [meeting_program.rs](../frontend/src-tauri/src/meeting_program.rs), `RecordedCalls` in [detector.rs](../frontend/src-tauri/src/call_detection/detector.rs), [MeetingProgram.tsx](../frontend/src/components/Meetings/MeetingProgram.tsx) |
| Notes: their editor with the times, and the text that is saved | [NotesEditor.tsx](../frontend/src/components/Notes/NotesEditor.tsx), [noteLines.ts](../frontend/src/components/Notes/noteLines.ts), [notesText.ts](../frontend/src/lib/notesText.ts), [meeting_notes.rs](../frontend/src-tauri/src/meeting_notes.rs) |
| Notes of a finished meeting, and while something is recorded | [NotesPanel.tsx](../frontend/src/components/MeetingDetails/NotesPanel.tsx), [NotesField.tsx](../frontend/src/app/_components/NotesField.tsx), [recordingNotes.ts](../frontend/src/lib/recordingNotes.ts) |
| Templates | [templates/](../frontend/src-tauri/src/summary/templates/), [SummaryTemplates.tsx](../frontend/src/components/SummaryTemplates.tsx), [SummaryTemplateEditor.tsx](../frontend/src/components/SummaryTemplateEditor.tsx) |
| Automatic summaries: too short, or of a continued meeting | [page.tsx](../frontend/src/app/meeting-details/page.tsx), [summaryInput.ts](../frontend/src/lib/summaryInput.ts), `mark_first_part_only` in [summary.rs](../frontend/src-tauri/src/database/repositories/summary.rs) |
| The summary on the page: the editor, and the times and the place for the tasks in it | [BlockNoteSummaryView.tsx](../frontend/src/components/AISummary/BlockNoteSummaryView.tsx), [summaryParts.ts](../frontend/src/components/AISummary/summaryParts.ts), [summaryTimes.ts](../frontend/src/lib/summaryTimes.ts), [SummaryTasks.tsx](../frontend/src/components/MeetingDetails/SummaryTasks.tsx) |
| Earlier summaries | [summary.rs](../frontend/src-tauri/src/database/repositories/summary.rs), [SummaryVersionsMenu.tsx](../frontend/src/components/MeetingDetails/SummaryVersionsMenu.tsx) |
| Formats of sounds and videos | [constants.rs](../frontend/src-tauri/src/audio/constants.rs), [decoder.rs](../frontend/src-tauri/src/audio/decoder.rs) |
| Import of a text | [text_import.rs](../frontend/src-tauri/src/text_import.rs) |
| Filter | [search.ts](../frontend/src/components/Meetings/search.ts), [MeetingFilterMenu.tsx](../frontend/src/components/Meetings/MeetingFilterMenu.tsx) |
| **Discuss in Claude** | [discussInClaude.ts](../frontend/src/lib/discussInClaude.ts), [discuss.rs](../frontend/src-tauri/src/claude/discuss.rs) |
| Markdown file, the sharing menu, dragging and **Open in** | [export.rs](../frontend/src-tauri/src/export.rs), [meetingFile.ts](../frontend/src/lib/meetingFile.ts), [Share.swift](../frontend/src-tauri/recording-window/Share.swift), [Drag.swift](../frontend/src-tauri/recording-window/Drag.swift), [dragOut.ts](../frontend/src/lib/dragOut.ts), [Programs.swift](../frontend/src-tauri/recording-window/Programs.swift), [OpenIn.tsx](../frontend/src/components/MeetingDetails/OpenIn.tsx), [useCopyOperations.ts](../frontend/src/hooks/meeting-details/useCopyOperations.ts) |
