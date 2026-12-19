# Run a model relay

Run the Talkloft model relay next to your speech recognition and LLM servers, so each dictation is processed there in one round trip. This guide is for people who already run their own inference servers, such as a whisper server and Ollama.

The relay does not run models and does not need a GPU. It receives the compressed audio of each spoken chunk and the settings for that dictation. It then runs speech recognition, dictionary replacements, and cleanup on the servers in its own settings. If the relay cannot be reached, your Mac processes that dictation step by step as usual.

> [!NOTE]
> The relay sees what you say in plain text: the audio, the transcribed text, your dictionary, profile instructions, and selected text used as context. It keeps them in memory only, never writes them to disk, and does not log them. Run it on a machine you trust.

## What you need

- A machine with Docker and Docker Compose, ideally the same machine or network as your inference servers.
- A clone of this repository on that machine.
- A way for your Macs to reach the relay: a private network such as Tailscale, or a reverse proxy with HTTPS.

## 1. Write the relay settings

```bash
cd apps/sync-server
cp ../relay/relay.example.yaml relay.yaml
```

Edit `relay.yaml`. It lists speech recognition (`stt`) and cleanup (`llm`) servers, tried from top to bottom. The example points at a whisper server and an Ollama server on `192.168.0.10`.

- Use private network IP addresses for your own servers. A name such as `http://ollama:11434` counts as a cloud address.
- Cloud services, such as Anthropic, Deepgram, or ElevenLabs, start only with `allow_cloud: true` on that entry.
- API keys can only be references: `env:<VARIABLE>` or `file:/run/secrets/<name>`. Plain keys are refused.

## 2. Start the relay

The relay is the `relay` service in the same `compose.yaml` as the sync server. If you have no `.env` file yet, copy `.env.example` to `.env`. In it, set `TALKLOFT_RELAY_PUBLIC_URL` to the address your devices use to reach the relay. If you keep `relay.yaml` somewhere else, set `TALKLOFT_RELAY_CONFIG_FILE` to its path. Then start the relay:

```bash
docker compose --profile relay up -d --build
```

This also starts the sync server. To run only the relay, add the service name: `docker compose --profile relay up -d --build relay`.

The relay listens on port `8790`, opened only on `127.0.0.1` in the example. To reach it from other machines, set `TALKLOFT_RELAY_BIND` in `.env` to this machine's private network address. You can also put a reverse proxy with HTTPS in front. After editing `relay.yaml`, reload it without a restart:

```bash
docker compose kill -s HUP relay
```

## 3. Create a token for each device

```bash
docker compose exec relay talkloft-relay token create --name "my laptop"
```

The command shows a connection link that starts with `talkloft-relay:` and a QR code, once.

## 4. Connect your Mac

1. Open **Relay** in the Talkloft settings window.
2. Under **Connect to a relay**, paste the connection link and press **Connect**.
3. Press **Check connection**.
4. Turn on **Dictate with integrated processing**. To use the relay only for some apps, leave the switch off and set **Processing** to **Integrated** on those profiles' **Dictation** tab instead.

The recording pill shows **Processing on the relay** while the relay works.

## Remove a device

On the relay server, list and revoke tokens:

```bash
docker compose exec relay talkloft-relay token list
docker compose exec relay talkloft-relay token revoke "my laptop"
```

If the device also uses sync, remove it from the **Devices** list on the **Sync** screen too.

## Next steps

- [Sync settings with your own server](self-host-sync.md)
- [Where your data goes](../data-and-privacy.md)
