# Changelog

All notable changes to Talkloft are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Media while recording** in **General > Input** pauses what is playing, or lowers the Mac's volume to 20%, while you record, and puts it back when recording ends. Talkloft resumes only what it paused. The default, **Leave as is**, changes nothing.

## [0.1.1] - 2026-12-18

The first public release, for macOS on Apple Silicon. It includes everything listed under 0.1.0, with the changes below.

### Changed

- The **About** screen in Settings is shorter. The version line shows only the version, and the update hint is one sentence. The five license rows are now one **Open Source Licenses** row, and **View** shows all the notices in one text block.
- Downloading a speech recognition model from its card switches to that model only after the download finishes and is verified. If the download fails or you stop it, Talkloft keeps using the model it had.
- In the preview panel, Esc closes the **All keys** overlay (opened with ?) and leaves the preview open. Before, it cancelled the whole preview. If another dictation is still being recorded or processed, Esc still closes the whole panel.
- Opening Talkloft again while it is running, from the Applications folder or Spotlight, brings up the settings window.
- Get Started marks a step as done only when its task is done. Otherwise the step list shows **Skipped**, and a model that is downloading or loading shows **In progress**. On the model step, **Download and Continue** starts the download and moves on.
- The **Try It in Another App** step shows the record shortcut and tells you whether the text went into the other app, into the Talkloft window, or only onto the clipboard.
- The Accessibility hint in Get Started and the manual name the list that macOS 27.2 shows, **Device Control and Data Access**.
- Deleting an API key, removing a sync device, and changing the recovery passphrase of a connected device now ask you to confirm.
- A profile that never gets used because a profile above it matches the same app first now shows a warning and a **Move above** button.
- Descriptions in Settings and Get Started are shorter and plainer. Some labels are renamed, such as **No LLM** and **Detect language automatically**, and warnings that were part of a label now appear as a hint below it.

### Fixed

- Changing the import mode after previewing a settings file no longer applies the file with the first mode. The preview closes and asks you to choose the file again.
- Result messages in **Sync** and **Relay** no longer disappear when the screen changes after an action, such as skipping the recovery passphrase or disconnecting.
- Pressing Enter in the sync key rotation field now runs the same 12-character check as the button.
- Clicking another sentence while editing one in the preview panel keeps your edit. Before, the edited text was lost and could overwrite the clicked sentence.
- After you switch to another on-device model of the same provider, dictation uses the new model. Before, it could keep using the model that was already loaded.

## [0.1.0] - Not published

Built as a release draft on 2026-12-04 and not published. Everything here ships in 0.1.1.

### Added

- Dictation into any app: hold or tap a shortcut, speak, and the cleaned-up text is typed at the cursor. A recording pill shows the progress below the text cursor, or at the bottom center of the screen when the app does not report the cursor position.
- On-device speech recognition (Qwen3-ASR-1.7B by default) and a dictionary that fixes English technical terms in Korean speech.
- Cleanup by a language model that keeps your words and tone: a local model through Ollama or LM Studio, your own server, or a cloud API with your own key. An output check moves on to the next provider, or to the transcript with dictionary replacements, when the model answers or summarizes instead of cleaning up.
- Profiles per app, each with its own shortcut, tone, speech recognition, and cleanup settings.
- A preview panel to review the text sentence by sentence, edit or re-speak a sentence, and then insert it.
- Selected text as context for a reply, or as text to rewrite by saying what to change.
- A playground in Settings to tune cleanup on recent dictations or a new recording, and save the result as a profile.
- A stats screen with usage, time saved, quality, speed, and cost, computed from the local history.
- Remote and cloud speech recognition (Deepgram, ElevenLabs) with fallback to the on-device model.
- A self-hosted sync server for profiles, the dictionary, prompts, and optionally the history, with end-to-end encryption.
- A self-hosted model relay that runs speech recognition and cleanup for your devices.
- Language packs: Korean (stable, with English terms mixed in) and English (experimental).
- Interface in Korean and English.
- Opt-in update checks through GitHub Releases. Updates are signature-checked and applied when Talkloft restarts.
- The `talkloft` command-line tool for settings, history, the dictionary, prompts, stats, and evaluation, and an MCP server for agents.

[0.1.1]: https://github.com/jang2162/talkloft/releases/tag/v0.1.1
[0.1.0]: https://github.com/jang2162/talkloft/releases/tag/v0.1.0
