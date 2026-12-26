# Changelog

All notable changes to Talkloft are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.1] - 2026-12-26

This release adds an update channel to the Mac app.

**Coming from 0.4.0 or earlier? The keys in the preview panel changed in 0.5.0.** **⌘Enter** now only inserts the text. To insert and send, press **⌘⇧Enter**. See the [0.5.0 notes](https://github.com/jang2162/talkloft/releases/tag/v0.5.0) for this and the other changes.

**The server has not changed since 0.5.0.** If you run a 0.5.0 server, you do not need to update it.

### Added

- **Update channel** in **Settings > About** sets which versions Talkloft gets. **Stable**, the default, gets released versions only. **Preview** also gets versions that are not released yet. If you switch back to **Stable**, Talkloft stays on the current version until a newer stable version is released. The choice applies to this Mac only and does not sync. See [Updates](docs/manual/en/getting-started.md#updates).

## [0.5.0] - 2026-12-26

**The keys in the preview panel changed. ⌘Enter now inserts the text and does not send it.** To insert and send, press **⌘⇧Enter**. **Enter** starts a new line. The single-key shortcuts, such as **E**, **R**, and **I**, are gone.

The app and the server can be updated in either order. The 0.3.0 and 0.4.0 apps work with this server, and this app works with the 0.4.0 server.

### If you run a server

Coming from 0.3.0 or 0.4.0, in `apps/server` of your clone:

1. Back up first: `docker compose stop`, then `docker compose cp server:/data "$HOME/talkloft-backup-before-0.5.0"`. Copy `.env` and `compose.override.yaml` separately, because the backup does not include them.
2. Get the new version: `git fetch --tags` and `git checkout v0.5.0`.
3. Build and start it: `docker compose up -d --build`.
4. Check it: `docker compose exec server talkloft-server migrate status` says `version 7, up to date`.

To go back, check out the version you had and run step 3 again. **Do not restore `server.db` from the backup**, or devices miss changes. Coming from 0.2.0 or earlier, follow [Move from the two old servers](docs/manual/en/how-to/self-host-server.md#move-from-the-two-old-servers) instead.

### Added

- Edit the preview by voice. Say what to change, and Talkloft rewrites the whole text (**⌘K**) or only the part you selected (**⌘J**). You can also say the selected part again (**⌘R**), or press the record shortcut to add text at the cursor. If an edit fails, your text stays as it was, and you can run the same words again without speaking.
- Undo and redo (**⌘Z**, **⌘⇧Z**) in the preview cover typing, voice edits, and cleaning up again with another profile.
- Three shortcuts for the preview panel in **General > Input**: **Edit all**, **Edit selection**, and **Say again**. You can change or remove them. They work only inside the panel.
- `llm.edit_timeout_ms` and `llm.edit_budget_ms` set how long a voice edit may take. The defaults are 15 and 30 seconds. If you use a relay, its own time limit can end a long edit sooner. See [If an edit takes too long](docs/manual/en/how-to/review-before-typing.md#if-an-edit-takes-too-long).
- The server admin console shows this month's usage. **Accounts** shows speech, tokens, and storage for each account, and speech and tokens for each device. **Relay** shows the calls, failures, and tokens for each inference server. You can also set the limits of an account there with **Set limits**. See [See usage and set limits](docs/manual/en/how-to/self-host-server.md#see-usage-and-set-limits).
- Talkloft now tells you when your account on a Talkloft server reaches a limit. For a monthly relay limit, it says once that the dictation was processed without the relay and when you can use the relay again. If the dictation failed, it always says why. For the storage and device limits, **Sync** says what to do. **Before you set limits on an account in use, update the app to 0.5.0 on every device of the account.** Older apps do not say that a limit was reached. See [Talkloft says a limit is used up](docs/manual/en/troubleshooting.md#talkloft-says-a-limit-is-used-up).

### Changed

- **The preview panel has new keys. ⌘Enter now inserts the text without sending it.** Before, it inserted the text and then pressed Enter. To insert and send, press **⌘⇧Enter**. Enter alone now starts a new line instead of inserting.
- **The preview panel is now one text editor instead of a list of sentences.** Letters and Space type text, so the single-key shortcuts (**E**, **R**, **I**, **?**, and **1**–**9**), holding Space, **⌘E**, and moving between sentences are gone. Press **⌘1**–**⌘9** to clean up again with another profile. The marks on changed sentences and putting back one sentence are gone too.
- The preview panel opens where the recording pill was, and the pill stays hidden while the panel is open.
- If you start another dictation before the preview opens, the preview waits until that recording ends. Pressing Esc during that recording no longer discards the text that is waiting.
- Korean text in the Mac app, the server admin console, the Android app, the command line, and server messages now uses one polite style and one word for each action. Some labels changed, such as **수정** for editing and **삭제** for deleting. English screens lost the same redundant sentences.
- The settings window of the Mac app has a new look, shared with the server admin console. Actions that cannot be undone, such as deleting a key or disconnecting a device, now all ask in the same dialog. Fields that differ from the default show a reset button.
- While the preview panel is open, the **Edit selected text** shortcut changes the part you selected in the panel.
- `talkloft --help` now uses the same Korean words and polite style as the app. A few more labels follow, such as **녹음 종료 후 실행** in the playground and **추론 강도** (**Reasoning effort**) on the Relay screen of the admin console.

### Fixed

- If your account reaches its storage limit, Talkloft now empties deleted items on the server to make room. This helps most with deleted history. Deletions are uploaded even when other changes do not fit, and settings are uploaded even when history does not fit.
- If only uploads keep failing for a day, sync now appears in the to-do list. Before, received changes hid the failure.
- Cleanup with Claude Haiku 5.5, the default API model, no longer fails on some short dictations. The model's thinking used up the output limit, so the cleaned text was cut off and Talkloft fell back to your next provider or to the text without cleanup. Talkloft now turns thinking off for this model, unless `effort` is `xhigh` or `max`.
- Other Claude models that may think before they answer get a higher output limit.
- In the preview panel, **right ⌘** and **right Option** now work in key combinations such as **⌘Enter** even when that key alone is a record shortcut. Before, the key started a recording, so **right ⌘** and Enter did not insert the text with the default settings. Pressing the key alone still records.
- On an iPhone, choosing the language in the server admin console no longer zooms the page.

## [0.4.0] - 2026-12-25

This release is mostly about the self-hosted server. If you run one, we recommend updating it. The app works with the 0.3.0 server, and the 0.2.0 and 0.3.0 apps work with this server.

### Added

- The server keeps daily totals for each account and device: speaking time, tokens, and requests, and the calls to each inference server. `talkloft-server usage` shows them by month. They hold no text, audio, or times of day, and the server deletes them after 13 months. See [What the server operator can see](docs/manual/en/data-and-privacy.md#what-the-server-operator-can-see).
- `talkloft-server account limit` sets limits for an account: monthly speaking hours, monthly cleanup tokens, dictations at once, sync storage, devices, and sync requests per minute. There are no limits until you set one. **We recommend that you do not set limits on accounts in use yet.** The app does not say when a limit is reached: it processes the dictation on the Mac, or fails if speech recognition is set to remote only. A later version of the app will tell you. A dictation that has started always finishes, and an account over its storage limit can still download, delete, and change its sync key.
- `TALKLOFT_RELAY_MAX_SESSIONS` sets how many dictations the relay processes at once for all accounts. The default is still 32.
- `TRUST_PROXY` names the reverse proxy in front of the server. With it, the server limits connection attempts from each address.

### Changed

- Updating the server upgrades its database. To update from 0.3.0, back up the server, update your clone, and run `docker compose up -d --build` in `apps/server`. You can still go back to 0.3.0 afterwards. See [Back up the server](docs/manual/en/how-to/self-host-server.md#back-up-the-server).
- The server takes very large sync uploads one at a time and splits very large downloads into more pages. Ordinary sync is not affected.
- An account keeps its 10 newest codes for connecting another device. Older ones stop working.
- `docker compose stop` now waits up to 40 seconds, so the server can finish the dictations it is processing.

### Fixed

- Dictation through the relay no longer waits while another device uploads a large sync.

## [0.3.0] - 2026-12-25

### Added

- One self-hosted server, `talkloft-server`, replaces the sync server and the model relay: one container, one address, one device list, and one device token for both. `TALKLOFT_ROLES` turns either side off.
- A web admin console (off by default) manages accounts, devices, invites, inference servers, and API keys.
- The server answers `GET /health` and `GET /ready` for monitors and load balancers, and `talkloft-server config check` checks every setting at once and shows the values in use.
- The server takes the common names `PUBLIC_URL`, `HOST`, and `PORT`. `MIGRATE_ON_START=false` leaves database upgrades to `talkloft-server migrate`.
- After a later update upgrades the server's database, you can still go back one release.
- Connect the relay from the app in one step: **Also use this server's relay** while you connect sync, or **Use the sync server's relay** on the **Relay** screen.

### Changed

- The app sends a relay token only to the server that issued it. If the server address changes, even from an IP address to a name or from `http` to `https`, connect to the relay again.
- Key names that start with `talkloft-sync-` or `relay_origin.` belong to the app and can no longer be used for API keys.
- Sync now reports an error if the server address you connected with redirects to another address. Make that address answer directly, or disconnect each Mac and connect it again with the final address. See [Move sync to a new address](docs/manual/en/how-to/self-host-server.md#move-sync-to-a-new-address).

### Removed

- The `talkloft-sync-server` and `talkloft-relay` images and programs, and the `.env` variables `TALKLOFT_SYNC_PUBLIC_URL`, `TALKLOFT_RELAY_PUBLIC_URL`, `TALKLOFT_SYNC_BIND`, `TALKLOFT_RELAY_BIND`, and `TALKLOFT_RELAY_CONFIG_FILE`.
- **If you run a server from an earlier version, move your data before you update it.** Stop the old containers without `-v`, run `talkloft-server import-legacy`, turn the relay on for the moved accounts, and keep the old addresses working. Do not go back to the old servers afterwards. See [Move from the two old servers](docs/manual/en/how-to/self-host-server.md#move-from-the-two-old-servers).

### Security

- If you imported a settings file that named the sync token or the encryption key as an API key, the app could send that value to the server written in the settings. This affects 0.2.0 and earlier releases with sync. Those names are now refused.
- If the sync server, or a proxy in front of it, redirected a request, the app followed it to an address you did not set. With a 307 or 308 redirect, it sent the request body there, including any invite, link, or recovery code in it. A redirect within the same server address also received the device token. This affects 0.2.0 and earlier. The app no longer follows these redirects.
- If `HTTP_PROXY` or `ALL_PROXY` was set, sync requests to an `http` server address went through that proxy. The proxy could read the invite, link, or recovery code and the device token. On a Mac, a web proxy (HTTP) set in the network settings did the same, even for addresses in its bypass list. This affects 0.2.0 and earlier. Sync now connects directly to `http` and loopback server addresses, and still uses the proxy for other `https` addresses.
- The same was true for integrated processing, the relay connection check, and the check for a relay on your sync server, with an `http` address. The proxy could read the relay token or the sync device token, and the audio, text, and settings sent with each dictation. This affects 0.2.0 and earlier. The check for a relay on your sync server is new in this release. These requests now connect directly to `http` and loopback addresses, and still use the proxy for other `https` addresses. The app now also connects directly to a speech recognition or cleanup server set with **Use the relay address** when its address is `http` with a private IP. Private IPs are `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10`, and `fc00::/7`. Loopback addresses already connected directly. **Test connection** for such a speech recognition server follows the same rule.

## [0.2.0] - 2026-12-20

### Added

- The recording pill has two buttons while you record. **Preview** opens the preview panel for this dictation only, and pressing it again turns that off. **Done** stops recording. Clicking them keeps the app you are typing in active.
- Pressing Enter while you record stops recording and submits the dictation. Talkloft takes Enter only during recording, so you cannot use it in other apps until recording ends. If you hold a modifier key such as Option to record, Enter and Tab do not respond. Use the buttons, or tap the record shortcut to start.
- Two new shortcuts in **General > Input**: **Preview this one** (Tab) and **Finish and submit** (Enter). You can change or remove both. If one of your own shortcuts already uses the same key, yours keeps working and the new one stays off.
- Shortcuts in **General > Input** and in profiles have a **✕** button that removes them. The record shortcut does not, because Talkloft needs it.
- **Media while recording** in **General > Input** pauses what is playing, or lowers the Mac's volume to 20% of its current level, while you record, and puts it back when recording ends. Talkloft resumes only what it paused. The default, **Leave as is**, changes nothing.
- `TALKLOFT_SYNC_BIND` and `TALKLOFT_RELAY_BIND` in the server's `.env` choose the address each port opens on, and `TALKLOFT_RELAY_CONFIG_FILE` sets where `relay.yaml` is.
- A `SHA256SUMS` file on the release page lists the checksum of every file in the release.

### Changed

- Profiles have two typing modes, **Type right away** and **Preview**. **Only when changed** is gone, and profiles that used it now open the preview after every dictation. That includes **AI Coding Tools**, unless you changed its typing mode. To type without a preview, choose **Type right away** on the profile's **Typing** tab.
- Pressing Tab a second time while you record turns the preview off again. Tab now goes to other apps as soon as recording ends. Before, Talkloft also took it during processing.
- Pressing Delete while you set a shortcut no longer removes the shortcut. Talkloft treats Delete like any other key. Use the **✕** button instead.
- Talkloft has a new logo, in the app icon, the menu bar, and Settings. The accent color is now the teal of the logo.
- Self-hosted servers read their addresses from a `.env` file next to `compose.yaml`. If you run a server from an earlier version, do this before you update it:
  - Copy `.env.example` to `.env`, and set `TALKLOFT_SYNC_PUBLIC_URL`. It no longer defaults to `http://localhost:8787`. Without it, `invite create` prints only the invite code.
  - If you edited the `ports` lines in `compose.yaml`, restore the file and set `TALKLOFT_SYNC_BIND` or `TALKLOFT_RELAY_BIND` instead.

### Fixed

- An update download that stops receiving data now ends after 60 seconds. Before, it never ended, and checking for updates did nothing until you restarted Talkloft.
- If an update cannot be installed when Talkloft quits, the **About** screen says why the next time you open it. When Talkloft runs from a place it cannot change, such as the opened `.dmg`, it asks you to move it to the Applications folder before it downloads anything.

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

[0.5.1]: https://github.com/jang2162/talkloft/releases/tag/v0.5.1
[0.5.0]: https://github.com/jang2162/talkloft/releases/tag/v0.5.0
[0.4.0]: https://github.com/jang2162/talkloft/releases/tag/v0.4.0
[0.3.0]: https://github.com/jang2162/talkloft/releases/tag/v0.3.0
[0.2.0]: https://github.com/jang2162/talkloft/releases/tag/v0.2.0
[0.1.1]: https://github.com/jang2162/talkloft/releases/tag/v0.1.1
[0.1.0]: https://github.com/jang2162/talkloft/releases/tag/v0.1.0
