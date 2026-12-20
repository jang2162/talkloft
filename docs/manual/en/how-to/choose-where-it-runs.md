# Choose where speech recognition and cleanup run

Pick where Talkloft turns your voice into text and where it cleans up that text. This guide is for people who want to use their own server or a cloud API instead of, or in addition to, the Mac itself.

Talkloft works in two stages:

1. **Speech recognition** turns your voice into text.
2. **Cleanup** sends that text to a language model (LLM) that removes filler words, fixes spacing and English terms, and keeps your tone.

Both are set in **General**. A profile can override them for one app (see [Set up profiles](set-up-profiles.md)).

## Speech recognition

Open **General > Speech Recognition** and pick a mode:

| Mode | What happens |
| --- | --- |
| **This device only** | The downloaded model runs on your Mac. Nothing leaves it. This is the default. |
| **Remote first, this device on failure** | Each chunk goes to the remote service first. If it fails or times out, the Mac's model handles that chunk. |
| **Remote only** | Only the remote service is used. The on-device model is not needed. |

For the remote modes, choose the **Type**:

- **My server**: a server with the OpenAI transcription API, such as the whisper.cpp `whisper-server`. Enter the **Remote server URL** with the version path (for example `http://192.168.0.10:8080/v1`) and the **Remote model** name.
- **Deepgram** (Nova-3) or **ElevenLabs** (Scribe): enter your **API key**. Talkloft stores it in the macOS Keychain.

Plain `http` addresses are accepted only for your own Mac and private networks. Use `https` for anything else.

## Cleanup

Open **General > Cleanup** and pick a method:

| Method | What happens |
| --- | --- |
| **API first, local on failure** | Anthropic first. If it fails, your own server. |
| **Local only** | Only your own server, such as Ollama or LM Studio. |
| **API only** | Only Anthropic. |
| **No LLM** | No cleanup. Talkloft types the transcript after your dictionary replacements. |

- For your own server, press **Find** to look for Ollama (`localhost:11434`) and LM Studio (`localhost:1234`), then choose a model. The recommended local model is Gemma 4 E4B (`gemma4:e4b` in Ollama).
- For the API, enter your Anthropic **API key**. The default model is Claude Haiku 5.5.
- OpenAI, Gemini, OpenRouter, and other OpenAI-compatible APIs are set up through a file. Export your settings from **Import & Export**, add the provider to `config.yaml`, and import the file again.

If every cleanup provider fails, Talkloft still types the uncleaned transcript. Your words are not lost.

## Use a relay for both stages

A model relay is the part of your own Talkloft server that sits next to your speech recognition and LLM servers. With a relay, your Mac sends the audio once and gets the finished text back. See [Run your own Talkloft server](self-host-server.md).

## Next steps

- [Where your data goes](../data-and-privacy.md)
- [Set up profiles for your apps](set-up-profiles.md)
