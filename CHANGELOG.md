# Changelog

All notable changes to Talkloft are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - Unreleased

The first public release, for macOS on Apple Silicon.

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

[0.1.0]: https://github.com/jang2162/talkloft/releases/tag/v0.1.0
