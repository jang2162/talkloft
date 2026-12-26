# Getting started

Install Talkloft, finish the setup steps, and dictate your first sentence into another app. This guide is for people using Talkloft for the first time on a Mac.

## Before you start

- A Mac with Apple Silicon and macOS 13.4 or later.
- 16 GB of memory or more. To run a cleanup model on the same Mac as well, 24 GB or more is recommended.
- About 2.2 GB of free disk space for the default speech recognition model.
- A network connection for the model download. Dictation itself works offline with the on-device model.

## 1. Install the app

1. Download `Talkloft_<version>_aarch64.dmg` from the [latest release](https://github.com/jang2162/talkloft/releases/latest).
2. Open the `.dmg` file and drag **Talkloft** to the **Applications** folder.
3. Open Talkloft from the **Applications** folder.

Talkloft runs from the menu bar. The settings window opens with the **Get Started** steps.

Talkloft has no Dock icon. To open settings later, click the Talkloft icon in the menu bar. If a crowded menu bar hides the icon, open Talkloft again from the **Applications** folder or Spotlight. The settings window appears.

## 2. Go through the setup steps

The **Get Started** window has nine steps. You can skip any step and come back later. The step list shows **Skipped** for a step you passed without finishing its task. While the speech recognition model downloads or loads, its step shows **In progress**. Skipped items stay in the readiness list at the top of the menu bar menu and on the **Home** screen.

To show the window in English or Korean, use **App language** in the top-right corner of the first step.

| Step | What you do |
| --- | --- |
| **Where Your Data Goes** | Read what stays on your Mac and what can leave it. See [Where your data goes](data-and-privacy.md). |
| **Permissions** | Allow **Microphone** and **Accessibility**. Talkloft asks for no other permissions. |
| **Microphone** | Pick the recording device and check that the level bars move when you speak. |
| **Speech Recognition Model** | Press **Download and Continue** to start downloading the recommended model and go to the next step. Shortcut practice opens once the model is ready. |
| **Shortcut Practice** | Dictate into the text box in the window. You can also change the record shortcut here. |
| **Cleanup Method** | Choose a local server (Ollama or LM Studio), an API key, or no cleanup. |
| **Profiles** | Turn the built-in profiles on or off: **AI Coding Tools**, **Messenger**, and **Documents**. |
| **Try It in Another App** | Dictate into another app, such as TextEdit. The step tells you whether the text went into that app, into the Talkloft window, or only onto the clipboard. |
| **Updates** | Choose whether Talkloft checks for new versions once a day. It is off unless you turn it on. See [Updates](#updates). |

Expected result: after the last step, the readiness item in the menu bar menu shows **Ready**.

### Accessibility permission

Talkloft needs Accessibility access for the global shortcut, for sending the paste keys, and for reading the window title and cursor position. Press **Open Settings** to open a list under **System Settings > Privacy & Security**, and turn on **Talkloft** there. The list's name depends on your macOS version, for example **Accessibility**, or **Device Control and Data Access** on macOS 27.2. The setup window notices the change and moves on.

> [!NOTE]
> macOS sometimes does not apply an Accessibility permission to an app that is already running. If the step still shows the permission as off, press **Restart App**.

## Updates

Talkloft checks for a new version only when you ask it to:

- **Check for updates automatically** on: once a day, Talkloft downloads the new-version info (`latest.json`) from GitHub Releases. If there is a new version, it downloads the update file too. GitHub sees your Mac's IP address when it does. Nothing else is sent.
- Off (the default): Talkloft checks only when you press **Check for Updates** in **Settings > About**.

You can change the choice in the **Updates** setup step or in **Settings > About**.

**Update channel** in **Settings > About** sets which versions Talkloft gets. The choice applies to this Mac only and does not sync.

- **Stable** (the default): released versions only.
- **Preview**: also versions that are not released yet, which can have more problems. To find them, Talkloft asks GitHub for the list of releases (`api.github.com`). When a preview version is released, Talkloft moves on to the released version by itself.

If you switch back to **Stable**, Talkloft stays on the current version until a newer stable version is released. To go back sooner, install the `.dmg` of the [latest release](https://github.com/jang2162/talkloft/releases/latest).

When a new version is found, Talkloft downloads it in the background and checks its signature. A file whose signature does not match is not installed, and **Settings > About** shows the reason. The new version is applied the next time Talkloft starts. Press **Restart Now** in **Settings > About**, or quit Talkloft from the menu bar and open it again. Talkloft does not offer **Restart Now** while you are recording, while a dictation is being processed, or while the preview panel is open.

Expected result: after the restart, **Settings > About** shows the new version.

> [!NOTE]
> Automatic updates come only with signed and notarized releases. If you installed a build named `…_unsigned.dmg`, download the new `.dmg` from the [latest release](https://github.com/jang2162/talkloft/releases/latest) and replace the app instead.

## 3. Dictate into another app

1. Open a text field in any app, for example a new TextEdit document.
2. Hold the right <kbd>Option</kbd> key, say a sentence, and release the key.
3. Watch the recording pill below your text cursor. It shows **Recording**, then **Transcribing** and **Cleaning up**.

Expected result: the cleaned-up text is typed into the text field.

The record shortcut uses the **hybrid** mode by default:

- Hold the key for 0.5 seconds or longer to record while you hold it. Releasing the key stops recording.
- Tap the key to start recording hands-free. Tap it again to stop.
- Press <kbd>Esc</kbd> while recording or processing to cancel. Nothing is typed.

You can change the shortcut and the mode in **General > Input**.

## Quiet music while you record

If music or a video is playing, its sound can reach the microphone. Choose what happens in **General > Input > Media while recording**:

- **Leave as is**: nothing changes. This is the default.
- **Pause**: Talkloft pauses what is playing and resumes it when recording ends. It does not start anything that was already paused.
- **Lower volume**: Talkloft lowers the volume of your Mac to 20% of its current level and restores it when recording ends. Calls get quieter too.

## If the text does not appear

- Talkloft types the text only if the app where you started recording is still in front. If you switched apps, the text stays on the clipboard and the recording pill tells you so.
- For other problems, see [Troubleshooting](troubleshooting.md).

## Next steps

- [Choose where speech recognition and cleanup run](how-to/choose-where-it-runs.md)
- [Set up profiles for your apps](how-to/set-up-profiles.md)
- [Review text before it is typed](how-to/review-before-typing.md)
