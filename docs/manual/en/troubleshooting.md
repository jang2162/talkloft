# Troubleshooting

Find the symptom you see, then follow the fix. This page is for people whose dictation does not work as expected on a Mac.

## The shortcut does nothing after I allowed Accessibility

**Cause:** macOS sometimes does not apply an Accessibility permission to an app that is already running.

**Fix:** Press **Restart App** in the setup window, or quit Talkloft from the menu bar menu and open it again. If it still does not work, open the list where you turned Talkloft on, under **System Settings > Privacy & Security**. Its name depends on your macOS version, for example **Accessibility**, or **Device Control and Data Access** on macOS 27.2. Remove the old **Talkloft** entry with the minus button, and turn Talkloft on again.

## Nothing is recorded, or the microphone level stays flat

**Cause:** Talkloft has no microphone access, or it records from another device.

**Fix:**

1. Open **System Settings > Privacy & Security > Microphone** and turn on **Talkloft**.
2. Open **General > Input** in Talkloft and check the **Input device**. Speak and check that the bars move.

## Media does not pause or resume while recording

**Cause:** **Pause** uses macOS features that Apple does not document, so a macOS update can stop it from working. Talkloft pauses only the app that macOS treats as the current player. When it cannot tell what is playing, it leaves media alone. If you play and pause the same app yourself while recording, Talkloft cannot tell, and resumes it when recording ends.

**Fix:** Choose **Lower volume** in **General > Input > Media while recording**. It has no effect on outputs whose volume your Mac cannot change, such as some HDMI displays.

## The text was put on the clipboard instead of being typed

**Cause:** Talkloft types only into the app where you started recording. If you switched apps while it was processing, or the app did not accept the paste keys, the text stays on the clipboard. The recording pill says which case it was.

**Fix:** Click where you want the text and press <kbd>⌘</kbd><kbd>V</kbd>. To paste the last result again later, set the **Paste last result again** shortcut in **General > Input**.

## The shortcut stops working in some apps

**Cause:** Some apps turn on macOS Secure Input, for example in password fields and some terminals. While it is on, apps cannot see key presses. If a shortcut cannot work around it, the menu bar menu shows a warning line with the name of the app that holds Secure Input.

**Fix:** Leave the password field or close the app that holds Secure Input. Talkloft keeps a regular key combination, such as <kbd>Control</kbd><kbd>Option</kbd><kbd>Space</kbd>, working through Secure Input. A single modifier key such as the right <kbd>Option</kbd> does not, so set a combination if you dictate in such apps often.

## "Couldn't read the settings, so dictation didn't start"

**Cause:** The settings file could not be read, for example after a newer version wrote it.

**Fix:** The settings window shows the reason and three choices. **Reset to defaults** moves the old file aside and creates new settings. **Import YAML** creates new settings from files you exported earlier. Your history, models, and logs are not touched.

## The first cleanup after a while is slow

**Cause:** A local server such as Ollama unloads the model when it is idle. Talkloft asks the server to load the model when you start recording, and cleanup waits until loading finishes. The recording pill shows **Loading model** meanwhile.

**Fix:** Wait for it, or press <kbd>Esc</kbd> to cancel. To keep the model loaded, change the keep-alive setting of your local server.

## "This address isn't the server that issued the token"

**Cause:** The address of your Talkloft server changed, for example from an IP address to a name or from `http` to `https`. Talkloft sends a relay token only to the server that issued it.

**Fix:** Connect to the relay again. See [When a server address changes](how-to/self-host-server.md#when-a-server-address-changes).

## The relay refuses the token

**Cause:** The device was revoked, or the relay is off for your account. Accounts moved from the old sync server start with the relay off.

**Fix:** Ask your server operator to turn the relay on for your account. A new link does not help while it is off. If the device was revoked, connect with a new link. See [Run your own Talkloft server](how-to/self-host-server.md).

## Talkloft says a limit is used up

**Cause:** The operator of your Talkloft server set a limit for your account.

**Fix:**

- **Speech or cleanup limit:** The limit is for each month, and the message shows when you can use the relay again. Until then, Talkloft works without the relay. If dictation fails, change speech recognition to run on this Mac, or ask your server operator to raise the limit.
- **Storage limit:** Received changes still arrive, but new changes stay on this device. Ask your server operator to raise the limit. Most of the storage is dictation history. Deleting history in the Android app frees part of it. Deleting dictionary entries or profiles frees almost nothing, but if an item you just added does not fit, deleting it clears the message.
- **Device limit:** On a connected device, open **Sync** and remove a device you don't use. Then connect again. The same link still works until it expires.

## The server shows no invite link or QR code

**Cause:** `PUBLIC_URL` is not set on the server.

**Fix:** Set it in `apps/server/.env` to the address your devices use, run `docker compose up -d`, and create the link again.

## Report a problem

1. Open **Troubleshooting** in the settings window.
2. Under **Export Diagnostics**, press **Choose Location and Create**. The zip file holds logs, a copy of your settings, and system information. It does not contain what you dictated unless you choose to include content debug logs.
3. [Open an issue](https://github.com/jang2162/talkloft/issues) and attach the file.

## Next steps

- [Getting started](getting-started.md)
- [Where your data goes](data-and-privacy.md)
