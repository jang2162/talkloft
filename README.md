<p align="center"><b>English</b> | <a href="README.ko.md">한국어</a></p>

<h1 align="center">Talkloft</h1>

<p align="center">Speak, and polished text lands at your cursor. You choose where it runs: your device, your server, or your own API keys.</p>

<!--
Screenshot slot (docs/guideline/public-docs/01-images.md). Not captured yet: the app name may change before release.
When the name is settled, capture the English UI and replace this comment with:

<p align="center">
  <img src="docs/manual/images/preview-panel.png" width="700" alt="The preview panel showing a cleaned-up Korean sentence with one changed word highlighted, above the Insert and Edit keys">
</p>

Shot list: docs/superpowers/reports/2026-12-03-readme.md, "Screenshots".
-->

## Overview

Developers who think in Korean often speak a mix of Korean and English technical terms: "main 브랜치에 push 하고 PR 올려 줘". General dictation tools mangle the English terms or rewrite the speaker's tone. Talkloft transcribes your speech, fixes terms with your own dictionary, and cleans up the text with a language model that is told to keep your words and tone. It then types the result into the app in front of you.

Everything runs on your Mac by default. You can move speech recognition or cleanup to your own server, or to a cloud API with your own key. Talkloft is for people on Apple Silicon Macs who write prompts, messages, and documents in Korean mixed with English.

## Features

- Dictate into any app: hold or tap a shortcut, speak, and the cleaned-up text is typed where your cursor is.
- Keep your voice on your Mac: speech recognition runs on the device, and cleanup can use a local model through Ollama or LM Studio.
- Pick a different setup per app with profiles: each profile has its own shortcut, tone, speech recognition, and cleanup settings.
- Review the text sentence by sentence in a preview panel, edit or re-speak a sentence, then insert it.
- Use selected text as context for a reply, or rewrite the selection by saying what to change.
- Tune cleanup in the playground, then save the result as a profile, and see usage, time saved, and cost on the stats screen.
- Bring your own servers: remote or cloud speech recognition (Deepgram, ElevenLabs), a self-hosted sync server with end-to-end encryption, and a self-hosted model relay.

The built-in language packs are Korean (stable, with English terms mixed in) and English (experimental). The app's interface is available in Korean and English.

## Installation

Requirements:

- A Mac with Apple Silicon (M1 or later). Intel Macs are not supported.
- macOS 13.4 or later.
- 16 GB of memory or more. To run the cleanup model on the same Mac as well, 24 GB or more is recommended.
- About 2.2 GB of free disk space for the default speech recognition model (Qwen3-ASR-1.7B).

Talkloft is released for macOS only. Windows, iOS, and Android versions are planned but not available yet.

1. Download `Talkloft_<version>_aarch64.dmg` from the [latest release](https://github.com/jang2162/talkloft/releases/latest).
2. Open the `.dmg` file and drag **Talkloft** to the **Applications** folder.
3. Open Talkloft from the **Applications** folder.

The release is signed with a Developer ID certificate and notarized by Apple, so macOS opens it without a warning. Each release also has a `.sha256` file. To check the download, run the following command in the folder that holds both files:

```bash
shasum -a 256 -c Talkloft_<version>_aarch64.dmg.sha256
```

The check prints the file name followed by `OK`.

## Quick Start

1. Open Talkloft. The **Get Started** window opens and walks you through eight steps. Allow **Microphone** and **Accessibility** access, download the speech recognition model, and pick a cleanup method. Without a cleanup method, Talkloft types the transcript with only your dictionary replacements applied.
2. Open any text field, for example a new TextEdit document. Hold the right <kbd>Option</kbd> key, speak, and release the key.
3. A small recording pill appears below your text cursor and shows **Transcribing**, then **Cleaning up**. The cleaned-up text is then typed into the text field.

For longer speech, tap the right <kbd>Option</kbd> key once to start and tap it again to stop. The [getting started guide](docs/manual/en/getting-started.md) explains each setup step.

## Documentation

- [Getting started](docs/manual/en/getting-started.md)
- [Where your data goes](docs/manual/en/data-and-privacy.md)
- [Choose where speech recognition and cleanup run](docs/manual/en/how-to/choose-where-it-runs.md)
- [Set up profiles for your apps](docs/manual/en/how-to/set-up-profiles.md)
- [Review text before it is typed](docs/manual/en/how-to/review-before-typing.md)
- [Use selected text](docs/manual/en/how-to/use-selected-text.md)
- [Tune cleanup in the playground](docs/manual/en/how-to/tune-cleanup-in-the-playground.md)
- [Change the dictation language](docs/manual/en/how-to/change-the-dictation-language.md)
- [Sync settings with your own server](docs/manual/en/how-to/self-host-sync.md)
- [Run a model relay](docs/manual/en/how-to/self-host-relay.md)
- [Troubleshooting](docs/manual/en/troubleshooting.md)

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup, the checks CI runs, and how to contribute a language pack.

## License

MIT License. See [LICENSE](LICENSE) for details. Code and models from other projects are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
