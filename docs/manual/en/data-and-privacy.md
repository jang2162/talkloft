# Where your data goes

This page lists what Talkloft keeps on your Mac and what it sends, for each setup you can choose. It is for anyone who wants to check before speaking into the app.

## What stays on your Mac

| Data | Where it is kept |
| --- | --- |
| Your voice | In memory only, while it is processed. Talkloft does not write recordings to disk unless you turn on the setting `history.keep_recent_audio`, which keeps recent recordings for the playground. |
| Dictation history and corrections | `~/Library/Application Support/talkloft/data/talkloft.db`. History is kept until you delete it. |
| Settings, profiles, and dictionary | `~/Library/Application Support/talkloft/data/settings.db` |
| API keys, sync keys, and relay tokens | The macOS Keychain. Settings hold only a reference such as `keychain:anthropic`. |
| Logs | `~/Library/Application Support/talkloft/data/logs/`. Logs hold IDs, timings, and error types, not what you said. |
| Content debug logs | Only while you turn on **Content debug mode** on the **Troubleshooting** screen: dictated text is written to `logs/content-YYYYMMDD.log`. The mode turns off after 1 or 24 hours, and the file is deleted 24 hours after it turns off. |
| Playground results | `~/Library/Application Support/talkloft/data/playground/runs/`. Each playground run keeps its input and results there. |
| Stats | Calculated from the local history. Nothing is sent anywhere. |

When you start recording with text selected, the history keeps that selected text with the dictation. The setting `history.store_context: false` keeps only its length and a hash.

## When Talkloft uses the network

Talkloft uses the network only for work you asked for:

- Downloading a speech recognition model you chose.
- Calling the speech recognition and cleanup providers you configured.
- Checking an API key or a server connection when you press the button.
- Talking to the Talkloft server you connected, for sync and for the relay.
- Checking for updates: once a day if you turned on **Check for updates automatically**, otherwise only when you press **Check for Updates**. See below.

Talkloft does not send usage data or analytics. It does not check in the background whether your servers are up.

## What each setup sends

| Setup | What leaves your Mac | Where it goes |
| --- | --- | --- |
| On-device speech recognition | Nothing | — |
| Cleanup on a local server (Ollama, LM Studio) | Transcribed text, dictionary terms, profile instructions, and selected text used as context | The server address you entered. On `localhost`, nothing leaves your Mac. |
| Cleanup through an API (Anthropic or an OpenAI-compatible API) | The same as the line above. Not your voice. | That company |
| Speech recognition on your own server | Audio of each spoken chunk, and the end of the text transcribed so far (up to 120 characters) as context. Dictionary terms too, if `vocabulary: true` is set for that server. | The server address you entered |
| Cloud speech recognition: Deepgram | Audio of each spoken chunk. Dictionary terms too, if `vocabulary: true` is set. | Deepgram. Talkloft asks Deepgram not to use it for model training. |
| Cloud speech recognition: ElevenLabs | Audio of each spoken chunk. Dictionary terms too, if `vocabulary: true` is set. | ElevenLabs. No-retention mode is available only on ElevenLabs enterprise plans. |
| Model relay | Audio, transcribed text, dictionary, profile tone and instructions, your prompt rules, and selected text used as context | Your Talkloft server. Its relay keeps them in memory only and passes them to the inference servers in its settings. Whoever controls its admin console can change those servers. |
| Sync server | Encrypted profiles, dictionary, and prompt rules. Dictation history only if you turn it on. | Your Talkloft server. For sync, it stores only ciphertext and cannot read the content or the item names. |
| Update check | A request for `latest.json`, and for the update file when there is a new version. With **Update channel** set to **Preview**, also a request for the list of releases. No settings, history, or usage data. GitHub sees your Mac's IP address. | GitHub Releases (`github.com/jang2162/talkloft`, and `api.github.com` for the list). Off unless you turn on **Check for updates automatically** or press **Check for Updates**. |

The settings screens show the same information next to each choice. For example, the **Cleanup** tab names the host that receives the transcribed text.

API keys that a server operator enters on the server are a different matter: the operator, and anyone who holds a backup of the server's data volume, can read them. See [Run your own Talkloft server](how-to/self-host-server.md).

## What the server operator can see

Whoever runs the Talkloft server you connect to cannot see what you said or synced through this information, but can tell when and how much you use Talkloft. If you run the server yourself, that is you.

- Account names, device names, when each device was connected, and when it was last seen.
- How many items you sync, how large they are, and their type, such as profile or dictionary.
- The time, type, size, and duration of each request, in the server log.
- Which inference server handled each recording, when you use the relay.
- Daily totals for each account and device: how long you spoke, how many tokens cleanup used, and how many requests you sent. For each inference server, the totals also show how often it was called and how often it failed. The server deletes them after 13 months, or when the account is deleted.

The totals stay on the server. They hold no text, audio, app names, or times of day.

The relay itself handles your audio and text unencrypted while it processes them. See the table above.

## What is never synced

- Your voice and API keys.
- Device settings: shortcuts, microphone, and the speech recognition and cleanup servers.
- The selected text and processing details stored with each dictation.

> [!WARNING]
> Sync is not a backup. If you lose every device and did not set a recovery passphrase, nobody can open the data on the sync server. Each device keeps its own local copy.

## Next steps

- [Choose where speech recognition and cleanup run](how-to/choose-where-it-runs.md)
- [Run your own Talkloft server](how-to/self-host-server.md)
