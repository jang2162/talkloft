# Run your own Talkloft server

Run one server that keeps your settings the same on every Mac and, if you want, processes dictations on your own inference servers. This guide is for people who can run a Docker container.

The server has two roles, both on by default, on one address:

- **Sync** keeps profiles, the dictionary, and prompt rules the same across devices. The server stores only encrypted data.
- **Relay** receives the audio of a dictation and runs speech recognition, dictionary replacements, and cleanup on your inference servers, in one round trip. It runs no models and needs no GPU.

An optional **admin console** in the browser manages accounts, devices, and inference servers.

> [!WARNING]
> Know what the operator of this server can see:
>
> - "The server cannot read your data" is true for **sync only**. The relay handles audio, transcribed text, your dictionary, profile instructions, and selected text in plain text. It keeps them in memory only and does not log them.
> - The operator, and anyone who holds a backup of the data volume, **can read the API keys** stored on the server.
> - Anyone who gets into the admin console **can take your future dictations**, for example by changing an inference server address.

If you run the earlier sync server or model relay, go to [Move from the two old servers](#move-from-the-two-old-servers) before you start this one.

## What you need

- A machine with Docker and Docker Compose, such as a home server, a NAS, or a small VPS. For the relay, the same machine or network as your inference servers.
- A clone of this repository on that machine, at the tag of the [latest release](https://github.com/jang2162/talkloft/releases/latest). The image is built from the repository. After cloning, run `git checkout <tag>` with the tag shown on that page. Do not use a tag that ends in `-preview` and a number: those are for trying the app before a release.
- A way for your Macs to reach the server: a private network such as Tailscale, or a reverse proxy with HTTPS. Talkloft accepts plain `http` only for the same computer and private network IP addresses.

Run every command in this guide in `apps/server`.

## Start the server

1. Create the settings file:

   ```bash
   cd apps/server
   cp .env.example .env
   ```

2. Edit `.env`:

   | Variable | Default | What it sets |
   | --- | --- | --- |
   | `PUBLIC_URL` | empty | The address your devices use to reach the server, for example `https://talk.example.ts.net`. Use the final address, not one that redirects, because the app does not follow redirects. |
   | `TALKLOFT_BIND` | `127.0.0.1` | The address of this machine that port `8787` opens on. To reach it from other machines without a proxy, use the private network address. |
   | `TALKLOFT_ROLES` | `sync,relay` | `sync`, `relay`, or both. |

   > [!IMPORTANT]
   > If `PUBLIC_URL` is empty, the server creates **no invite links, connection links, or QR codes**. The commands print only a code or a token, and the Mac app connects to the relay **only with a link**.

3. Start the server and check it:

   ```bash
   docker compose up -d --build
   docker compose exec server talkloft-server health
   ```

   The second command prints `ok`.

   For a monitor or a load balancer, use `GET /health` (the server is running) and `GET /ready` (it can also use its database) on port `8787`.

## Turn on the admin console and log in

The console is **off by default**. It listens on port `8788`, apart from the port your devices use. You can do everything except move data with [commands](#commands) instead.

1. In `.env`, turn the console on:

   ```text
   TALKLOFT_ADMIN_LISTEN=0.0.0.0:8788
   ```

2. Apply it and create the admin key:

   ```bash
   docker compose up -d
   docker compose exec server talkloft-server admin-key create
   ```

   The key is shown once. Running the command again replaces the key and ends every open login.

3. Open the console in one of these ways. Plain `http` on a private network address such as `192.168.x.x` is refused. A Tailscale address (`100.64.0.0/10`) is accepted.

   | From | What to do |
   | --- | --- |
   | The server machine | Open `http://127.0.0.1:8788`. |
   | Another computer, over SSH | Run `ssh -L 8788:127.0.0.1:8788 <user>@<server>` there, then open `http://127.0.0.1:8788`. |
   | Tailscale | Set the two variables below, then open `http://<TAILSCALE_IP>:8788`. |
   | An HTTPS reverse proxy on the server machine | Point the proxy at `127.0.0.1:8788`, set `TALKLOFT_ADMIN_PUBLIC_URL` to the `https` address, and run `docker compose up -d`. |

   For Tailscale, add these to `.env` with the server's Tailscale IP, then run `docker compose up -d`. Names such as `*.ts.net` work only with `https`.

   ```text
   TALKLOFT_ADMIN_BIND=<TAILSCALE_IP>
   TALKLOFT_ADMIN_PUBLIC_URL=http://<TAILSCALE_IP>:8788
   ```

   With `TALKLOFT_ADMIN_BIND` set to the Tailscale IP, `127.0.0.1:8788` no longer opens, so the first two ways stop working.

4. Paste the admin key under **Admin key** and press **Log in**.

A login ends after 30 minutes without use, after 12 hours, or when the server restarts. **If it ends while you edit the relay settings, your unsaved edits are lost.**

> [!WARNING]
>
> - Do not save the admin key or API keys as passwords in your browser. Keep the admin key in a password manager you trust.
> - The login cookie is also sent to **other ports of the same host name**. If that host runs a service you do not trust, give the console its own host name.

## Add inference servers and keys

The relay has no inference server until you add one.

### In the console

1. Open **Relay**.
2. Under **Speech to text** and **Cleanup**, press **Add** and fill in **Type**, **Address**, **Model**, and **API key** if the server needs one. Entries are tried from top to bottom.
3. Press **Test**, then **Save**. Nothing applies before you save.

- **If you change an address or type, you must enter the API key again.**
- **Restore previous** brings back **one** earlier version only.
- Saving in the console removes the comments from `relay.yaml`.

### In a file

```bash
cp relay.example.yaml relay.yaml
chmod 644 relay.yaml
```

Edit `relay.yaml`, then copy it into the server, check it, and reload:

> [!WARNING]
> The copy replaces the settings you saved in the console and keeps no earlier version of them.

```bash
docker compose cp relay.yaml server:/data/relay/relay.yaml
docker compose exec server talkloft-server config check
docker compose kill -s HUP server
```

The copy keeps the file's permissions, so the file must be readable by everyone (`0644`). API keys can only be references: `env:<VARIABLE>` or `file:/run/secrets/<name>`. For an `env:` key, put the value in `.env` and pass only its name to the container in `compose.override.yaml`:

```yaml
services:
  server:
    environment:
      ANTHROPIC_API_KEY: ${ANTHROPIC_API_KEY}
```

Never write a key itself in that file. Keep the host file of a `file:` secret outside the repository.

Keys that you enter in the console are files in the data volume. `relay.yaml` refers to them by full path, so **if the data folder path changes, edit those `file:` references**.

### Private and cloud addresses

- Write your own servers as **private network IP addresses**, such as `http://192.168.0.10:8080/v1`.
- A name such as `http://ollama:11434` or `*.ts.net` counts as a **cloud** address. It needs a confirmation (`allow_cloud: true` in the file), and **it gets no health check**: when it is down, dictations still try it and wait.
- A cloud service such as Anthropic, Deepgram, or ElevenLabs also needs the confirmation.

## Invite yourself and connect your Mac

1. Create an invite link. In the console, open **Accounts** and press **Create invite**. Or run:

   ```bash
   docker compose exec server talkloft-server invite create --name "me"
   ```

   The link is shown once, works once, and expires after 7 days. The account may use the relay unless you turn off **Allow relay** or add `--no-relay`.

2. In Talkloft, open **Sync**. Under **Connect to a server**, paste the invite link and press **Connect**.
3. Choose **What to sync**. Profiles, dictionary, and prompt rules are on by default. Dictation history is off by default. To use the relay too, check **Also use this server's relay** and read what will be sent. The box appears when the server has at least one inference server and the account's relay is on. If it is missing, [use the relay later](#use-the-relay-later). Press **Next**.
4. Set a **Recovery passphrase**. If you skip it and lose every device, nobody can open the data on the server.
5. Press **Start first sync**.

### Connect another Mac

1. On the connected Mac, open **Sync** and press **Create link code** under **Link a new device**.
2. On the new Mac, open **Sync**, paste the code under **Connect to a server**, and press **Connect**. A link code works once and expires after 10 minutes.
3. If the new Mac already has its own profiles or dictionary, choose whether to merge them with the server's values or replace them.

> [!WARNING]
> The link code contains the sync key. Do not share it.

### Use the relay later

One device token opens both sync and relay. On a connected Mac, open **Relay**, press **Use the sync server's relay**, then **Use it**.

Then press **Check connection** and turn on **Dictate with integrated processing**. To use the relay only for some apps, leave the switch off and set **Processing** to **Integrated** on those profiles' **Dictation** tab. The recording pill shows **Processing on the relay** while the relay works. If the relay cannot be reached, your Mac processes that dictation step by step.

Talkloft 0.2.0 and earlier do not have the button. Connect them to the relay [with a link](#give-a-device-only-the-relay).

## Give a device only the relay

Use this for a device that does not sync, or for Talkloft 0.2.0 and earlier. It needs `PUBLIC_URL`.

1. In the console, open **Accounts** and press **Add relay device** on an account, or **Create account** first. Or run:

   ```bash
   docker compose exec server talkloft-server account create --name "relay only"
   docker compose exec server talkloft-server device create --account <ACCOUNT_ID> --name "my laptop"
   ```

   The connection link starts with `talkloft-relay:` and is shown once. The account must have the relay turned on.

2. In Talkloft, open **Relay**. Under **Connect to a relay**, paste the link and press **Connect**.

## See usage and set limits

In the console, **Accounts** shows this month's speech and cleanup tokens for each account and device, and how much sync data the account stores. **Relay** shows the calls to each inference server, including failed ones. Months are in UTC. "Partly estimated" means that an inference server did not report its token counts.

There are no limits until you set one:

1. On the account, press **Set limits**.
2. Fill in only what you want to limit. An empty field means no limit, and `0` blocks all use.
3. Press **Save**. The server follows the new limits from the next request.

If you lower a limit below what the account already uses, the dialog says what will happen. A dictation that has started always finishes, and stored data is never deleted.

> [!WARNING]
> Before you set a limit, update Talkloft on every device of the account. Talkloft 0.4.0 and earlier do not say when a limit is reached. They process the dictation on the device, or fail if speech recognition is set to remote only.

You can do the same with the `usage` and `account limit` [commands](#commands).

## When a server address changes

The app sends a relay token only to the server that issued it. **If the server address changes, connect to the relay again**, even when it is the same machine, for example after you switch from an IP address to a name or from `http` to `https`.

If Talkloft says **This address isn't the server that issued the token. Reconnect to the relay.**:

- With a link: create a new link and paste it under **Reconnect with another link** on the **Relay** screen.
- With the sync server's relay: press **Use the sync server's relay** on the **Relay** screen. It connects the relay to **the address that sync connected with**. The button shows whenever the relay in use cannot send the sync token to that address, whether the address differs or the token cannot be read. If the sync server's address itself changed, [connect sync again](#move-sync-to-a-new-address) first.

Keep in mind:

- Reconnecting **removes the key from every provider that used the relay token as its key and does not point to the new server**, whether you moved it on purpose or never updated a gateway provider's address. Set its key again.
- **Do not enter a new API key in the entry that holds the relay token** (such as `relay-home`). It replaces the token, and the relay stops working.
- Key names that start with `talkloft-sync-` or `relay_origin.` belong to the app. You cannot use them for API keys.

### Move sync to a new address

Sync keeps using the address you connected with, and the app cannot edit it. Keep that address working if you can. To change it, connect each Mac again:

1. Set `PUBLIC_URL` to the new address and run `docker compose up -d`.
2. On one Mac, make sure you know the recovery passphrase. If you are not sure, set a new one under **Change recovery passphrase** on the **Sync** screen.
3. On that Mac, press **Disconnect** on the **Sync** screen. A relay that uses the same device token is disconnected too.
4. Create a [recovery invite](#if-you-lose-every-device) for the same account and use it on that Mac. If Talkloft asks how to combine the values, choose **Merge**.
5. On each other Mac, press **Disconnect**, then [connect it with a link code](#connect-another-mac) from the first Mac. Choose **Merge**: **Replace with the server's values** would drop edits that Mac never uploaded from its current values.
6. [Use the relay](#use-the-relay-later) again.

A **new** invite would create a new, empty account, so use the recovery invite.

If the old address is already dead **and** you do not know the passphrase, start over with a new account:

1. Set `PUBLIC_URL` to the new address, run `docker compose up -d`, and [create a new invite](#invite-yourself-and-connect-your-mac).
2. On one Mac, press **Disconnect**, connect with the invite, and set a recovery passphrase.
3. On each other Mac, press **Disconnect**, then [connect it with a link code](#connect-another-mac) and choose **Merge**.

Each Mac keeps its own values, so those are merged. You **lose** anything that is only on the server and on none of your Macs, and the record of deletions: something you deleted can come back from a Mac that still had it. The old account stays on the server until you delete it.

## If you lose a device

1. Revoke it: **Sync** > **Devices** > **Load devices** > **Remove** in the app, **Revoke** on the console's **Accounts** screen, or:

   ```bash
   docker compose exec server talkloft-server device list
   docker compose exec server talkloft-server device revoke <ACCOUNT_ID> <DEVICE_ID>
   ```

   Revoking cuts off sync and relay for that device token. A relay connected with its own link is a separate device, so revoke it too.

2. The lost device still knows the sync key. Change it under **Change the sync key** on the **Sync** screen, then connect your other devices again.

### If you lose every device

You need the recovery passphrase you set when you first connected.

1. Press **Recovery invite** for the account in the console, or find the account ID and run:

   ```bash
   docker compose exec server talkloft-server account list
   docker compose exec server talkloft-server invite create --recover <ACCOUNT_ID>
   ```

2. On the new Mac, open **Sync**. Under **Recover with a recovery invite**, paste the **Recovery invite link**, enter the **Recovery passphrase**, and press **Recover**.

## Move from the two old servers

The sync server (`sync-server`, port `8787`) and the model relay (`relay`, port `8790`) from 0.2.0 and earlier are now this one server. Your devices do not connect again, if the old addresses keep working.

> [!WARNING]
>
> - **Stop the old servers first.** The command refuses a running server, but some setups cannot detect one, and then changes made after the copy are lost.
> - **After the new server has been used, do not go back** to the old servers. Devices would miss changes.
> - **Never add `-v`** when you stop the old containers. It deletes the data you are about to move.

1. Update your clone and create the new settings file in `apps/server` (see [Start the server](#start-the-server), steps 1 and 2). Do not start the server yet. The old settings change like this:

   | 0.2.0 `.env` | Now |
   | --- | --- |
   | `TALKLOFT_SYNC_PUBLIC_URL`, `TALKLOFT_RELAY_PUBLIC_URL` | `PUBLIC_URL` (one address; use the sync address, or the relay address if you ran only the relay) |
   | `TALKLOFT_SYNC_BIND`, `TALKLOFT_RELAY_BIND` | `TALKLOFT_BIND` |
   | `TALKLOFT_RELAY_CONFIG_FILE` | None. `relay.yaml` lives in the data volume. Mount your old file into the move command (step 3) and pass its path inside the container to `--relay-config`. |

   If `relay.yaml` uses `env:` or `file:` keys, give the new container the same variables and files in `compose.override.yaml`. Keep the values in `.env`.

2. Stop and remove the old containers. `sync-server` is the old Compose project name; `docker compose ls -a` shows yours.

   ```bash
   docker compose -p sync-server down --remove-orphans
   ```

3. Find the old volume names, then move the data. The default names are `sync-server_sync-data` and `sync-server_relay-data`.

   ```bash
   docker volume ls
   docker compose run --rm --build \
     -v sync-server_sync-data:/old/sync:ro \
     -v sync-server_relay-data:/old/relay:ro \
     -v "$PWD/../sync-server/relay.yaml":/old/relay.yaml:ro \
     server import-legacy --sync-data /old/sync --relay-data /old/relay --relay-config /old/relay.yaml
   ```

   - If you set `TALKLOFT_RELAY_CONFIG_FILE`, mount that file instead.
   - If you ran only one of the two servers, leave out the lines and options of the other.
   - The command prints the number of accounts and relay devices, and any API key it could not read.

4. Start the new server:

   ```bash
   docker compose up -d
   ```

5. Turn on the relay for the accounts that need it. **Moved sync accounts have the relay off**, and so do accounts made from invites that you created before the move. Press **Turn relay on** in the console, or run:

   ```bash
   docker compose exec server talkloft-server account list
   docker compose exec server talkloft-server account relay <ACCOUNT_ID> on
   ```

   The old relay tokens are moved to a new account named `가져온 릴레이 기기` ("imported relay devices"), with the relay on.

6. Keep both old addresses working, because the apps store them.

   - With a reverse proxy, point both at port `8787`. For example, with Caddy:

     ```text
     sync.example.com, relay.example.com {
         reverse_proxy 127.0.0.1:8787
     }
     ```

   - If your devices connect to the ports directly, add the old relay port in `compose.override.yaml`, then run `docker compose up -d`:

     ```yaml
     services:
       server:
         ports:
           - "<PRIVATE_IP>:8790:8787"
     ```

     If you already have that file, add these lines to it. Do not overwrite it.

Talkloft 0.2.0 and earlier keep working with the new server: the protocol between the app and the server is unchanged.

The old relay commands are replaced: `token create` by `device create`, `token list` by `device list`, and `token revoke` by `device revoke`.

### If the move fails

- **`the old server is still running`**: stop the old containers and run the command again.
- **The command refuses because the new data folder is already in use**: if an earlier `import-legacy` succeeded, or any device has used this server, **do nothing**. The data is already there. Moving again from the old volumes would roll the server back: devices miss changes, and revoked devices return.

  Only if you have never completed a move and no device has used this server (you started it before you moved), run `docker compose down`, then `docker volume rm server_data`, and move again. This also deletes API keys entered in the console, `relay.yaml`, the admin key, and invites. Check the name with `docker volume ls`; do not remove the `sync-server_` volumes.
- **The server does not start, and `docker compose logs server` says `did not finish or is still running`**: an earlier move was interrupted. Do not empty the volume. Make sure no other move is running. Stop the server first: it keeps restarting, and once the leftover is gone it would create an empty `server.db`, so the move would be refused.

  ```bash
  docker compose stop
  ```

  Delete the leftover folder, and move again:

  ```bash
  docker compose run --rm --no-deps --entrypoint sh server -c 'rm -rf /data/.migrate-*'
  ```

  If the move then says ``already has `relay/relay.yaml` ``, the interrupted move had already placed that file. Delete only that file and move again:

  ```bash
  docker compose run --rm --no-deps --entrypoint sh server -c 'rm /data/relay/relay.yaml'
  ```

  When the move succeeds, run `docker compose up -d`.

  If the move says ``already has `server.db` `` because the server restarted while you cleaned up, delete the empty database **only if you never created a device or an account on this server**. Check with the server stopped:

  ```bash
  docker compose stop
  docker compose run --rm --no-deps server account list
  ```

  If it lists any account, **do not delete anything**. If it lists none, delete the database and move again:

  ```bash
  docker compose run --rm --no-deps --entrypoint sh server -c 'rm -f /data/server.db /data/server.db-wal /data/server.db-shm'
  ```

## Back up the server

Stop the server, copy the data folder, and start it again:

```bash
docker compose stop
docker compose cp server:/data "$HOME/talkloft-backup"
docker compose start
```

The folder must not exist yet. The copy holds the account database and the API keys, so keep it as safe as the server. **Keep it outside the repository**, or the next image build reads it too.

Use it to get back `relay.yaml` and the API keys (the `relay` folder), not to roll sync back. It does **not** include `.env` or `compose.override.yaml`; keep copies of those separately.

To get the `relay` folder back, stop the server, copy it in with the owner the server uses, and start again. This **replaces your current inference settings**:

```bash
docker compose stop
docker compose run --rm --no-deps --user root --entrypoint sh \
  -v "$HOME/talkloft-backup/relay:/backup:ro" server -c 'mkdir -p /data/relay && cp -a /backup/. /data/relay/ && chown -R talkloft /data/relay'
docker compose up -d
```

> [!WARNING]
> **Do not restore `server.db` from a backup or snapshot**, including volume, VM, and NAS snapshots. Devices expect the server's sequence numbers to only go up, so a rolled-back server makes them miss changes. It also brings back devices you revoked. If you lost or rolled back the server data, delete the account with `docker compose exec server talkloft-server account delete <ACCOUNT_ID> --yes` and connect again with a new invite. Each device still has its own values.

### Move to another machine

1. If devices will reach the new machine at another address, first make sure you know the recovery passphrase, while the old server still runs (see [Move sync to a new address](#move-sync-to-a-new-address), step 2).
2. On the old machine, stop the server, copy the data to a **new** folder, and remove the container so that it does not start again:

   ```bash
   docker compose stop
   docker compose cp server:/data "$HOME/talkloft-move"
   docker compose down
   ```

3. Copy the folder to the new machine. `talkloft-move` must not exist there yet:

   ```bash
   scp -rp "$HOME/talkloft-move" <user>@<new-server>:
   ```

4. On the new machine, clone the repository and copy your `.env`, your `compose.override.yaml`, and any secret files they point to. Change IP addresses in `.env` to those of the new machine.
5. Before the server has ever started there, load the data and start it:

   ```bash
   docker compose run --rm --build --no-deps --user root --entrypoint sh \
     -v "$HOME/talkloft-move:/backup:ro" server -c 'cp -a /backup/. /data/ && chown -R talkloft /data'
   docker compose up -d
   ```

Load this copy, **not an earlier backup**, and do not start the old server again. Either one rolls sync back. Delete both `talkloft-move` folders afterwards, because they hold your API keys. If devices reach the new machine at another address, see [When a server address changes](#when-a-server-address-changes).

## Commands

Run them with `docker compose exec server talkloft-server <command>`. `--help` lists the options (the help text is in Korean).

| Command | What it does |
| --- | --- |
| `invite create`, `invite list`, `invite delete <id>` | Manage invites. `--recover <account id>` creates a recovery invite. |
| `account list`, `account create`, `account rename`, `account relay <id> on\|off`, `account delete <id> --yes` | Manage accounts. |
| `account limit <id>` | Show the limits of an account, or set them: `--audio-hours 30` and `--tokens 500000` for each month (UTC), `--concurrent 2` for dictations at once, `--storage-mb 200` for sync, `--devices 5`, and `--requests-per-minute 300` for sync. `none` removes a limit, and `0` stops the use. There are no limits until you set one. A dictation that has started always finishes. Lowering a limit never deletes data. Most of the storage is dictation history, about 1 KB for each short dictation. Settings and the dictionary take little. A deleted item leaves a small record, so deleting frees part of its space at most, and only in Talkloft newer than 0.4.0. With `--devices`, connected devices stay connected. **Before you set a limit, update Talkloft on every device of the account.** Talkloft 0.4.0 and earlier do not say that a limit was reached. They process the dictation on the Mac, or fail if speech recognition is set to remote only. |
| `usage` | Show this month's totals for each account: speaking time, tokens, and requests. Add `--by-device`, `--account <id>`, `--month 2026-12`, or `--json`. `--upstream` shows the calls to your inference servers instead, including failed ones. Days and months are in UTC. See [what these totals hold](../data-and-privacy.md#what-the-server-operator-can-see). |
| `device list`, `device create`, `device move`, `device revoke` | Manage devices. |
| `admin-key create` | Create the console key. |
| `config check` | Check the settings and `relay.yaml`, and show the values in use. |
| `import-legacy` | Move data from the two old servers. |
| `migrate`, `migrate status` | Upgrade the database, or show its version. The server upgrades it when it starts, so you need this only if you set `MIGRATE_ON_START=false`. |
| `health` | Check that the server answers. |

## Next steps

- [Where your data goes](../data-and-privacy.md)
- [Choose where speech recognition and cleanup run](choose-where-it-runs.md)
- [Troubleshooting](../troubleshooting.md)
