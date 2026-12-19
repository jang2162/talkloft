# Sync settings with your own server

Run the Talkloft sync server with Docker and keep your profiles, dictionary, and prompt rules the same on every Mac. This guide is for people who use Talkloft on more than one device and can run a Docker container.

The server stores only encrypted data. It cannot read your profiles or dictionary, and it does not know the names of the items it stores. There is no public sign-up: accounts are created only from invite links that you make on the server.

## What you need

- A machine with Docker and Docker Compose, such as a home server, a NAS, or a small VPS.
- A clone of this repository on that machine. The image is built from the repository.
- A way for your Macs to reach the server: a private network such as Tailscale, or a reverse proxy with HTTPS. Talkloft accepts plain `http` only for the same computer and private network addresses.

## 1. Start the server

Set the address your devices use to reach the server, then start the container:

```bash
cd apps/sync-server
cp .env.example .env   # set TALKLOFT_SYNC_PUBLIC_URL to that address
docker compose up -d --build
```

The server listens on port `8787`. The example `compose.yaml` opens it only on `127.0.0.1`. To reach it from other machines, set `TALKLOFT_SYNC_BIND` in `.env` to this machine's private network address, or put a reverse proxy with HTTPS in front.

## 2. Create an invite link

```bash
docker compose exec sync-server talkloft-sync-server invite create --note "my laptop"
```

The command prints an invite link once. Copy it.

## 3. Connect the first Mac

1. Open **Sync** in the Talkloft settings window.
2. Under **Connect to a server**, paste the invite link and press **Connect**.
3. Choose **What to sync**. Profiles, dictionary, and prompt rules are on by default. Dictation history is off by default.
4. Set a **Recovery passphrase**. If you skip it and lose every device, nobody can open the data on the server.
5. Press **Start first sync**.

## 4. Connect another Mac

1. On the Mac that is already connected, open **Sync** and press **Create link code** under **Link a new device**.
2. On the new Mac, open **Sync**, paste the link code under **Connect to a server**, and press **Connect**. A link code works once and expires after 10 minutes.
3. If the new Mac already has its own profiles or dictionary, choose whether to merge them with the server's values or replace them.

> [!WARNING]
> The link code contains the sync key. Do not share it.

## Recover after losing every device

You need the recovery passphrase you set when you first connected.

1. On the server, find the account ID with `account list`, then create a recovery invite:

   ```bash
   docker compose exec sync-server talkloft-sync-server invite create --recover <account id>
   ```

2. On the new Mac, open **Sync**. Under **Recover with a recovery invite**, paste the **Recovery invite link**, enter the **Recovery passphrase**, and press **Recover**.

## Run the server safely

- Back up the data volume, but **do not restore the server from a backup or snapshot**. Devices expect the server's sequence numbers to only go up. If you lost or rolled back the server data, delete the account with `talkloft-sync-server account delete <id> --yes` and connect again with a new invite. Each device still has its own values.
- To move the server, stop it and copy `sync.db` together with its `-wal` and `-shm` files.
- To remove a lost device, use the **Devices** list on the **Sync** screen.

Other server commands: `invite create --recover <account id>`, `invite list`, `invite delete <id>`, `account list`, and `device list`. Run them with `docker compose exec sync-server talkloft-sync-server <command>`.

## Next steps

- [Run a model relay](self-host-relay.md)
- [Where your data goes](../data-and-privacy.md)
