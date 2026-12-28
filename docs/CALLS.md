# Offers to record calls

Meetily can stay in the background and offer to record when a call starts. It works with every app that uses the microphone for calls: Zoom, Teams, Telegram, Slack, and Google Meet, Yandex Telemost or other services in a browser. It requires macOS 14.2 or later.

## Use

1. Open **Settings > Recording** and choose what happens **When a call starts**: nothing, which is the default, an offer, or a recording.
2. Turn on **Open Meetily at login** if Meetily should always be ready. It starts without a window, with an icon in the menu bar.

With **Offer to record**, a card appears in the corner of the screen, also over a full-screen call:

- **Record** starts recording with your usual devices and model. The main window does not open.
- **Not Now** hides the card until the next call. Without an answer it disappears after a minute.
- **Never for ...** stops offers for that app. Undo it in the same settings.

About 15 seconds after the call ends, the card asks whether to stop. Nothing stops by itself.

With **Record**, every call is recorded at once, and a card says so. About 15 seconds after the call ends, another card counts down from 9 and then stops the recording, unless you choose **Keep Recording** or the call goes on. Calls in apps with **Never for ...** are left out. Tell the others that you record: in many countries that is required.

After that everything works as with any other recording, including [speakers](SPEAKERS.md).

Closing the main window keeps Meetily running. Quit it from the menu bar icon.

## Calendar

In the same settings, both off until you switch them on. macOS then asks once whether Meetily may see the calendars.

- **Remind me of meetings**: a card a minute before a meeting begins. **Join and Record** opens the link of the call and starts recording. Without a link the button only records. There is no card while something is being recorded.
- **Next meeting in the menu bar**: its name stands next to the icon from 15 minutes before until it ends, and the menu joins it.

Meetily reads the calendars of the Calendar app every minute, also those of Google if they are added there. All-day events, cancelled and declined ones are left out. Nothing is stored or sent. The card and the menu name the site that the link opens. Only addresses of meetings count, not other pages of these sites. Known links: Zoom, Google Meet, Teams, Webex, Whereby, Telemost, Jitsi, FaceTime, Slack, Kontur Talk, SberJazz, Discord.

## What counts as a call

macOS tells which programs use the microphone. Meetily checks this every two seconds; it does not listen, and needs no permission for it.

| Situation | Offer |
| --- | --- |
| An app uses the microphone and plays sound | After 4 seconds |
| An app only uses the microphone, for example while you wait alone | After 20 seconds |
| A messenger only uses the microphone (a voice message) | No |
| Dictation, voice assistants, recorders, other note takers, macOS services | No |

Meetily cannot see which site uses the microphone in a browser. Talking to a web page for a while can therefore look like a call.

## How it works

| Part | Location |
| --- | --- |
| Which programs can hold a call | [apps.rs](../frontend/src-tauri/src/call_detection/apps.rs) |
| When a call starts and ends | [detector.rs](../frontend/src-tauri/src/call_detection/detector.rs) |
| Core Audio and answers | [macos.rs](../frontend/src-tauri/src/call_detection/macos.rs) |
| Calendar | [calendar/](../frontend/src-tauri/src/calendar/), [Calendar.swift](../frontend/src-tauri/recording-window/Calendar.swift) |
| The card, a native panel that does not take the focus | [card.rs](../frontend/src-tauri/src/call_detection/card.rs) |
| Settings | [CallSettings.tsx](../frontend/src/components/CallSettings.tsx) |

The main window keeps running while it is hidden (`backgroundThrottling` in [tauri.conf.json](../frontend/src-tauri/tauri.conf.json)), because it collects the live transcript and saves the meeting. Closing it hides the whole app, so that utilities that quit apps without windows leave Meetily alone.

## Credits

The Core Audio process query is ported from [Meetily pull request 875](https://github.com/Zackriya-Solutions/meetily/pull/875) by omar7l (MIT License).
