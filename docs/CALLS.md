# Offers to record calls

Tandem can stay in the background and offer to record when a call starts. It works with every app that uses the microphone for calls: Zoom, Teams, Telegram, Slack, and Google Meet, Yandex Telemost or other services in a browser. It requires macOS 14.2 or later.

## Use

1. Open **Settings > Recording** and choose what happens **When a call starts**: nothing, an offer, or a recording. The first setup of Tandem proposes the offer, and its switch turns it off. Where Tandem was set up before it asked for this, nothing happens until you choose something.
2. Turn on **Settings > Application > Open Tandem at login** if Tandem should always be ready. It starts without a window, with an icon in the menu bar.

With **Offer to record**, a card appears in the corner of the screen, also over a full-screen call:

- **Record** starts recording with your usual devices and model. The main window does not open.
- **Not Now** hides the card until the next call. Without an answer it disappears after a minute.
- **Never for ...** stops offers for that app. Undo it in **Settings > Recording**, below **When a call starts**.

With **Record**, every call is recorded at once, and a card says so. Calls in apps with **Never for ...** are left out. Tell the others that you record: in many countries that is required.

About 15 seconds after the call ends, another card counts down from 9 and then stops the recording, unless you choose **Keep Recording** or the call goes on. This way nobody records an empty room for hours. A recording that was stopped too early can be [continued](MEETINGS.md#continue-a-meeting).

Only a recording that began with the call stops like that: from the card, by itself, or with **Join and Record** of a [reminder](#calendar). If you started it yourself, it can be about something else. Then the card only asks, and without an answer the recording goes on.

After that everything works as with any other recording, including [speakers](SPEAKERS.md).

Closing the main window keeps Tandem running. Quit it from the menu bar icon.

## Calendar

In **Settings > Recording**, all off until you switch them on. macOS then asks once whether Tandem may see the calendars.

- **Remind me of meetings**: a card a minute before a meeting begins. **Join and Record** opens the link of the call and starts recording. Without a link the button only records. There is no card while something is being recorded. After the call the recording stops with the countdown above, also if **When a call starts** is off: Tandem looks for the end of the call only during this recording. In an app with **Never for ...** it does not notice the end. Without a link it can be a meeting in a room, so it does not stop by itself.
- **Next meeting in the menu bar**: its name stands next to the icon from 15 minutes before until it ends, and the menu joins it.
- **Use titles and names for recordings**: a recording during a meeting gets its title, unless you [type one yourself](MEETINGS.md#while-something-is-recorded), and a summary does not replace that. The invited people are offered as [names of the speakers](SPEAKERS.md), and the list of meetings can be filtered by them. The name of an invited person is never set only because of the invitation: not everybody who is invited comes. Tandem gives a name by itself only to somebody whose [voice](SPEAKERS.md#voices) you have saved.

A recording belongs to the meeting that you chose in the reminder, or else to the one whose beginning is nearest, from 5 minutes before it until it ends. Only events with other people or with a link to a call count. If two different ones begin at the same time, the recording gets no title and no names. Some calendars know only addresses: then Tandem makes a name of the address, such as Anna Smith of anna.smith@example.com.

Tandem reads the calendars of the Calendar app every minute, when something in them changes and when the Mac wakes up, also those of Google if they are added there. While all three switches are off, it does nothing. All-day events, cancelled and declined ones are left out. Nothing is stored or sent, unless titles and names are used for recordings. Then the title and the names of a recorded meeting are kept with it in the database on this Mac, and the names go to the model that writes its summary, so that it spells them right. If that model is a service on the internet, the names leave the Mac. The list of names is not in the folder of the recording or in shared files, and Claude does not get it over the [connection](CLAUDE_CONNECTION.md) or with [**Discuss in Claude**](CLAUDE_SUMMARIES.md#discuss-a-meeting-in-the-claude-app). The names are not sent any more when the switch is off again. The title is used like every other title of a meeting, also in shared files and for Claude. The card and the menu name the site that the link opens. Only addresses of meetings count, not other pages of these sites. Known links: Zoom, Google Meet, Teams, Webex, Whereby, Telemost, Jitsi, FaceTime, Slack, Kontur Talk, SberJazz, Discord.

## What counts as a call

macOS tells which programs use the microphone. Tandem checks this every two seconds while a microphone is in use; it does not listen, and needs no permission for it. As long as nobody uses a microphone, Tandem waits until macOS says that one has started, which needs almost no energy. Only once a minute it looks by itself, in case it was not told.

| Situation | Offer |
| --- | --- |
| An app uses the microphone and plays sound | After 4 seconds |
| An app only uses the microphone, for example while you wait alone | After 20 seconds |
| A messenger only uses the microphone (a voice message) | No |
| Dictation, voice assistants, recorders, other note takers, macOS services | No |

Tandem cannot see which site uses the microphone in a browser. Talking to a web page for a while can therefore look like a call.

While something is recorded, the same check tells in which program the call is held, so that [the meeting shows it](MEETINGS.md#program-of-a-call). This does not depend on **When a call starts** or **Never for ...**, which are only about offers. Only the name and the identifier of the program are kept. If offers and automatic recordings are off, Tandem checks nothing while nothing is recorded.

## How it works

| Part | Location |
| --- | --- |
| Which programs can hold a call | [apps.rs](../frontend/src-tauri/src/call_detection/apps.rs) |
| When a call starts and ends, and which recording may stop by itself | [detector.rs](../frontend/src-tauri/src/call_detection/detector.rs) |
| In which program the call of a recording was held | `RecordedCalls` in [detector.rs](../frontend/src-tauri/src/call_detection/detector.rs), [meeting_program.rs](../frontend/src-tauri/src/meeting_program.rs) |
| When to look again | `Next` in [detector.rs](../frontend/src-tauri/src/call_detection/detector.rs) |
| Core Audio, news of every microphone, and answers | [macos.rs](../frontend/src-tauri/src/call_detection/macos.rs) |
| Calendar | [calendar/](../frontend/src-tauri/src/calendar/), [Calendar.swift](../frontend/src-tauri/recording-window/Calendar.swift) |
| Titles and names that are kept with a meeting | [meeting_events.rs](../frontend/src-tauri/src/meeting_events.rs), [calendarEvent.ts](../frontend/src/lib/calendarEvent.ts) |
| The card, a native panel that does not take the focus | [card.rs](../frontend/src-tauri/src/call_detection/card.rs) |
| Settings | [CallSettings.tsx](../frontend/src/components/CallSettings.tsx) |

macOS slows down an app without a visible window, and its timers come late then. Tandem asks not to be slowed down while a microphone is in use, a call has just ended or is recorded, and from 5 minutes before the time next to the icon or a reminder changes something. Long work asks for the same, also if nothing happens **When a call starts**: what is left to do after a recording, an import, a new transcript, the speakers, a summary, the search for tasks, the text of a dictation or of a file, and the download of a model. Otherwise Tandem lets macOS slow it down. See `without_nap` in [awake.rs](../frontend/src-tauri/src/audio/awake.rs).

The main window keeps running while it is hidden (`backgroundThrottling` in [tauri.conf.json](../frontend/src-tauri/tauri.conf.json)), because it collects the live transcript and saves the meeting. Closing it hides the whole app, so that utilities that quit apps without windows leave Tandem alone.

## Credits

The Core Audio process query is ported from [Meetily pull request 875](https://github.com/Zackriya-Solutions/meetily/pull/875) by omar7l (MIT License).
