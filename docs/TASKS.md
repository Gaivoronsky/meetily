# Tasks

What people agree on in a meeting is easily forgotten in its summary. Since version 0.9 Tandem collects it: who does what until when, in one list over all meetings. A click leads from a task to the place where it was said.

## Use

After each summary Tandem looks for the tasks of the meeting by itself. The model that has written the summary reads the transcript once more for that, see [what is sent](#what-is-sent). The summary does not wait for it.

- **Tasks** in the sidebar has the tasks of all meetings. The number beside it tells how many of your own are for today or overdue.
- **Home** shows the first three of these under **Due**, and nothing if there are none.
- **The summary of a meeting** has up to five of its open tasks right after the first sentence, and **Tasks** at the top opens all of them, see [below](#in-a-meeting).
- The name of the meeting below a task opens it at the line where the task was agreed on.

With a model on your computer the search waits until nothing is recorded, so that it does not slow down the live text. If you start it with a click, it begins at once. While it waits, the meeting says “Looking for tasks...” too: to begin at once, select **Stop** and then **Find tasks**. It also makes room for a summary and for a dictation that need such a model, and goes on afterwards.

To switch the search off, turn off **Settings > Summary > Find tasks**. New summaries have the tasks in their text then. You can still look for the tasks of one meeting with a click, and write tasks yourself.

## What is found

A task is something that somebody has said they will do, or was asked to do and did not refuse. It can also be something that has to be done and that nobody has taken on yet. Ideas, wishes and questions are no tasks, and neither is what was done already or taken back later in the meeting. Many meetings have none.

Each task has

- **a text**, in the language of the summary
- **who does it**, or **Nobody yet**
- **for whom**, if that was said
- **a day**: “by Friday” is the next Friday after the meeting. If the words do not lead to one day, you see the words, for example “next week”
- **the line** in the transcript. Your own notes are read too, and a task that is only in them has no line

At most 50 tasks are found in a meeting. If fewer than about 25 words were said and there are no notes, Tandem does not look by itself, and the summary has the tasks in its text. **Find tasks** still works.

**A model makes mistakes.** It can miss a task, take a remark for one, or give it to the wrong person. So look at the line if something seems wrong, and correct the task.

### When the day can be wrong

Tandem counts from the day of the meeting, and does not always know it:

- **Imported sound** does not say when it was recorded. So its tasks have only the words, such as “by Friday”, and you can choose the day.
- **An imported text** has the date of its file, which is often the day of the download. Look at the days of its tasks.
- **If you have continued a meeting on a later day**, “tomorrow” in the second part counts from the first day too.

## The list

| Tab | What is in it |
| --- | --- |
| **Mine** | Your open tasks: overdue, today, the next 7 days, later, and without a day. **Add a task** writes one of your own, without a meeting |
| **Others** | The open tasks of everybody else by their names, and those of nobody yet |
| **Done** | What was done in the last 90 days. In its meeting a task that is done stays longer |

The search looks in the texts, the names and the titles of the meetings.

## Correct a task

- **The circle** marks a task as done. It stays where it is until you leave the page, so a second click takes back a wrong one.
- **The text:** click it and change it. Enter or a click elsewhere saves it, and Escape leaves it as it was.
- **The day:** click it and choose another one, or **No date**.
- **Who does it:** **Mine** or **Give to...** in the **...** menu of the task.
- **Remove** in the same menu takes it out of all lists. **Undo** in the message brings it back.

### What you have touched stays

A task that you have written, changed, marked as done, removed or put into [Reminders](#reminders) stays as it is, whatever is found later. If a model finds it again, it is not added a second time: Tandem recognizes it by the words, the person and the line. In quite other words it can still come twice. Remove one of the two then.

## In a meeting

**Tasks** at the top of a [meeting](MEETINGS.md#the-page-of-a-meeting) opens its tasks beside the transcript: first yours, then those of the others, and then what is done. The number on the button is that of the open ones. At the end of the list you can add one.

- **Find tasks** looks for them in a meeting where nobody has looked yet, for example an old or an imported one. Tandem does not go through your old meetings by itself.
- **Look again** makes a [new search](#when-tandem-looks-again).
- **The [summary](MEETINGS.md#the-summary)** has the first five of the open ones: yours and then those of the others, by day, each in one line. There you can tick them off and change the text and the day. **All** leads to this list. **Find tasks** is there too if nobody has looked yet, unless the search is turned off in the settings.
- While it searches, the button and the summary show that, and **Stop** in the list ends it. Nothing opens by itself when tasks are found. If you quit Tandem, the search is not continued.
- A dot on the button means that the search has failed. The list and the summary say why, and have **Try again**.

## When Tandem looks again

Tandem looks again after every new summary of the meeting, also after one that covers a [continued meeting](MEETINGS.md#continue-a-meeting), and when you select **Look again**. What is found then takes the place of what was found before. A task that is not found again goes, unless [you have touched it](#what-you-have-touched-stays).

- **Retranscribe...** and **Identify speakers...** keep the tasks. The links lead to the line that is at this time now.
- If the transcript is replaced during a search, the result does not fit any more. Nothing changes then, and the list says “The transcript has changed meanwhile.”, with **Try again**.
- If you continue a meeting, the tasks of both parts are in one meeting.

## Who somebody is

The names come from the [speakers](SPEAKERS.md) of the meeting. Without speakers Tandem knows only the names that were said aloud, and many tasks are of nobody. If you name a speaker later, the tasks have the name too.

**“You” comes from the microphone.** In a [call](SPEAKERS.md#you-and-the-others-in-a-call) everything that your microphone has heard is you. If others sat in your room, their tasks can be among yours. In a meeting at one microphone nobody is “You” at first. If you are “Speaker 1” there, give this speaker the name **You**, and the tasks are yours. Or take a single one with **Mine**.

**The [page of a person](SPEAKERS.md#the-page-of-a-person)** has the open tasks of this person, and what others want to do for them. If you rename a person or put two together, the tasks follow. Somebody who did not speak, as in “Anna will send it”, is only a name, because there can be more than one Anna. If **Others** has only one Anna from **People**, the task stands with hers. It comes to her page when you give it to her with **Give to...**.

Two things do not follow the speakers:

- **What was yours when it was found stays yours**, also if you type your name in place of “You”. If this speaker was somebody else, give them the task yourself.
- **After a new search for speakers** a task keeps the name that it had, because the speakers can be other ones then. “Speaker 2” in such a task gets no name later. **Look again** finds the tasks with the new speakers, except those that you have touched.

## Reminders

On a Mac **Add to Reminders** in the **...** menu puts a task into the Reminders app, into the list that new reminders go to. It gets the text, the day without a time, and as its note the title of the meeting, with the name of whoever does the task if that is not you. This happens only when you click it.

- **It goes one way, and once.** What you do in Reminders does not come back: a task that is done or deleted there is still open in Tandem, and says that it is in Reminders. What you change in Tandem later does not change the reminder.
- The first time macOS asks whether Tandem may use Reminders. It has only one permission for that, which also allows to read them. Tandem does not read them. If you have refused it, allow Tandem in **System Settings > Privacy & Security > Reminders**.
- Reminders can synchronise its lists with iCloud or another account, and share them with others. That is up to your settings there.

## Claude

If you let [Claude read meetings](CLAUDE_CONNECTION.md), it can list the tasks too, also those that you have written yourself: “What have I promised until Friday?” It cannot change them. But it can put them wherever you have given it access, for example into another program for tasks.

## What is sent

After a summary the search asks the model that has written it, and after a click the one in **Settings > Summary**. **If that is a model on your computer, nothing leaves it.** If it is one of a company, the company gets a second request with the same transcript, and counts or charges it like the first one. If the answer cannot be read, Tandem sends the same text once more.

The model gets

- the day and the title of the meeting, the transcript with its times, and your notes. A note that you have begun during the recording has its time too, which helps to find the line that it is about. The time is never in the text of a task
- the names of the speakers, and which of them is you
- the tasks of this meeting that [you have touched](#what-you-have-touched-stays), so that it does not find them again. They come with the names of those who do them, also of somebody who was not in the meeting

It gets nothing else of your other meetings or of [**People**](SPEAKERS.md#people). See the [privacy policy](../PRIVACY_POLICY.md#llm-providers-optional).

The tasks are in the database on this computer. Open ones that were said in the meeting also go with its summary:

- into what **Copy summary** copies, and into the files of [**Share...**, **Open in** and **Save as Markdown...**](MEETINGS.md#share-and-save)
- into the message of [**Discuss in Claude**](CLAUDE_SUMMARIES.md#discuss-a-meeting-in-the-claude-app)
- into the files of [`tandem export meetings`](DICTATION.md#command-line), below a heading of their own

Each has its text as it is now, the name of whoever does it unless that is you, and the day. **A task without a line in the transcript is not there**, because it is only in your private notes, or you have typed it. What is done or removed is not there either. A summary that is an [e-mail to others](MEETINGS.md#share-and-save) goes without tasks. Only the files of `tandem export meetings` have them then too, apart from it.

Tandem shows no notification and plays no sound about a task.

## When something is deleted

- **With a meeting** go all of its tasks, also those that you have written there or marked as done. They cannot be brought back. What is in Reminders stays there.
- **If you delete a person**, the name stays in the tasks as text.
- **A task that you remove** is in no list any more, and Claude does not get it. It stays in the database until its meeting is deleted, so that the next search does not bring it back. One without a meeting is deleted the next time that Tandem starts.
- **A task that is done** stays in the database, also when it is not under **Done** any more. To delete one without a meeting, remove it before that.

## What it cannot do

- **Small models miss more** and mix up people and days more often, above all in a long meeting, which they read in parts. A larger model usually does better.
- It knows only what was said clearly. If the transcript has a wrong word, or a wrong speaker, the task has it too.
- Two tasks that are very much alike can be taken for one, if they were agreed on within a few lines or one of them has been in the list before. With another name or another number they are always two. A name at the beginning of a task does not count for that.
- There are no subtasks, no projects, no tasks that come back every week, and no reminders by Tandem itself.
- In languages that are written without spaces, such as Chinese, it is hard to tell whether two tasks are the same one. There a task can come twice, or be left out by mistake.

## Code

| Task | File |
| --- | --- |
| What is saved, who somebody is now, and putting a new search together with what is there | [task.rs](../frontend/src-tauri/src/database/repositories/task.rs) |
| Looking for tasks: when, what the model is told, and reading its answer | [find.rs](../frontend/src-tauri/src/tasks/find.rs), [request.rs](../frontend/src-tauri/src/tasks/request.rs), [answer.rs](../frontend/src-tauri/src/tasks/answer.rs) |
| Whether two tasks are the same one | [same.rs](../frontend/src-tauri/src/tasks/same.rs) |
| Commands, the setting and the event `tasks-changed` | [commands.rs](../frontend/src-tauri/src/tasks/commands.rs), [mod.rs](../frontend/src-tauri/src/tasks/mod.rs), [tasks.ts](../frontend/src/lib/tasks.ts) |
| Tasks in a summary, and in copies and files | [SummaryTasks.tsx](../frontend/src/components/MeetingDetails/SummaryTasks.tsx), `withOpenTasks` in [tasks.ts](../frontend/src/lib/tasks.ts) |
| Reminders | [reminders.rs](../frontend/src-tauri/src/tasks/reminders.rs), [Reminders.swift](../frontend/src-tauri/recording-window/Reminders.swift) |
| The list for Claude | `list_tasks` in [server.rs](../frontend/src-tauri/src/claude/server.rs) |

How the parts work together is in [architecture.md](architecture.md#tasks).
