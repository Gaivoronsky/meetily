# Updates

Since version 0.8 a Tandem that you have downloaded for macOS can find a new version and put it into its own place. Nothing is installed without a click of yours. An app that somebody has built from the source code has none of this: the public one must not take its place.

## New versions

Home asks once whether Tandem may look for a new version: **Look once a day** or **No**. Before you answer, Tandem does not ask GitHub for a new version by itself. **Settings > Application > Look for a new version once a day** changes it later. There you also see which version runs and when Tandem has looked last. **Check now** works with the switch off too.

- **GitHub sees a request with your IP address**, for a small file that belongs to the latest release. Tandem sends nothing else with it: not its version, no number for your Mac, and nothing about you or your meetings. See the [privacy policy](../PRIVACY_POLICY.md#updates).
- Tandem looks at most once a day, and not always at the same time. If that fails, for example without a connection, it tries again a day later.
- A new version is a row on Home. **What is new** opens its notes. The cross puts the row away until there is another version. There is no notification and no sound.

## Install an update

**Update...** shows what is new and what will happen. **Update and restart** begins. Tandem downloads the new version, checks that it was made by those who make Tandem, copies its database, and opens again. Your meetings and settings stay, and so do your folder for the data and opening at login.

- **Nothing is interrupted.** While something is recorded, dictated, transcribed, imported, summarized or downloaded, while Tandem looks for tasks, or while you have changes in a summary that are not saved, the button waits and says for what. You click it when that is done. If something begins during the download, the update stops before it changes anything, and the next click goes on without a second download as long as the window is open.
- If something begins in the last moment, when the new version has its place already, Tandem does not restart by itself. The new version comes when you click again, or the next time that you open Tandem.
- **Cancel** stops the download.
- The new version says on Home that it is there, until you close that or open Tandem the next time.
- A new version can need a newer macOS. Then Tandem says so, and the old version stays.

Tandem has no [paid membership at Apple](../README.md#the-first-start). So macOS takes every version for another app, and **you have to allow everything again**:

- The microphone, the system audio, the calendars and Reminders: macOS asks when Tandem needs them.
- Accessibility: Home has a button for it, as long as it is missing. If Tandem is in the list of macOS already and that does not help, remove it from the list and allow it again.
- The screen, if you draw on it while you dictate: allow Tandem in **System Settings > Privacy & Security > Screen & System Audio Recording**. **Settings > Other > Draw on the screen** says it as long as that is missing.
- The API keys: macOS asks once whether Tandem may use its item in the keychain. “Always Allow” ends it.
- The notifications, if you have switched them on, and the disk, if your data is on another one: macOS can ask about them too.

### Where Tandem has to be

Only an app in a folder where it can stay can be replaced. If you have opened Tandem in the disk image of its download, it tells you to drag it into Applications first.

If your account may not change the folder Applications, or another account has put Tandem there, Tandem cannot replace itself. It says so, and has a link to the download: an administrator of the Mac puts the new version into its place. Tandem never asks for the password of an administrator. If macOS says that Tandem was prevented from changing apps, allow it in **System Settings > Privacy & Security > App Management**, and try again.

## If an update fails

Tandem says why, and the old version goes on as before. The new app takes the place of the old one in a single step, and only when it is whole on the disk. So there is a working app also if the Mac has no power in the middle of it.

You can always take a new version from its [page on GitHub](https://github.com/Gaivoronsky/tandem/releases/latest) too.

### The copy of the database

A new version can change the database so that the old one cannot open it any more. So Tandem copies it just before the update, into the folder `before-update` in the [folder with all data](MEETINGS.md#folder-with-all-data). Other users of your Mac cannot open this folder.

The copy is not a backup. Tandem deletes it as soon as the new version has opened the database and has looked through all of it. What you delete in Tandem must not live on there. If you delete a sample of a [voice](SPEAKERS.md#voices) before that, the copy goes at once.

It stays only if something is wrong:

- If the new version cannot open the database, its message names the copy. To go back, quit Tandem and install the version that you had before. Then move `meeting_minutes.sqlite`, and `-wal` and `-shm` with the same name if they are there, to another folder, and put the file from `before-update` in its place. Keep what you have moved away.
- If the database has a fault, or fewer meetings than the copy, Tandem says so at every start and shows where the copy is. When you have seen that nothing is missing, put the folder into the Trash. Until then there is no other update, because its copy would take the place of this one.

If you may want to go back to an older version later, copy the whole folder with all data yourself before the update.
