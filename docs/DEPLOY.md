# Deployment and operations

> Last modified: 2026-12-17 | Base commit: `14c8ff8`

English | [繁體中文](zh-tw/DEPLOY.md)

## Requirements

- A Linux host with Docker Engine and the Compose plugin.
- A firewall that opens TCP 3301 (MCP, changeable in setup.sh) and TCP 65000–65100 (game ports) to the LAN. With the desktop GUI enabled, also TCP 3302 (SSH, changeable in setup.sh). RCON is only used inside the container and need not, and should not, be opened.
- Internet access for the container: Paper / Folia download the Mojang server file on their first start.

## Installation

```sh
git clone <repo> abmpt
cd abmpt/deploy
sudo ./setup.sh
```

The script re-runs itself with sudo when not started as root. Its prompts and messages are in English. In a terminal, questions are drawn with [gum](https://github.com/charmbracelet/gum) right below the explanation text (not full screen): arrow keys to move, `x` to tick (gum 0.14 also accepts Space), Enter to confirm, Ctrl+C to abort. After each answer the options fold into one line with the result, so you can scroll back through the whole run. Without gum, the script installs it first; see [Setup screens (gum)](#setup-screens-gum) below. When the input is not a terminal, gum cannot be installed, or `ABMPT_SETUP_PLAIN=1` is set, it asks line by line in plain text instead. The steps:

1. **Minecraft EULA**: explains that every instance this program creates **accepts the [EULA](https://aka.ms/MinecraftEULA) automatically**. Setup only continues after you choose "I agree" (type `yes` in text mode). The time and account of the agreement are recorded in `.env`.
2. **Network**:
   - Choose the host address the ports are published on. The default is the detected LAN IP.
   - Enter the MCP port (default 3301). It cannot be in the game port range or equal the SSH port; if another program or container already uses it, the script says which and asks again.
   - Choose the connection type: HTTPS (default, self-signed CA) or plain HTTP (see [Plain HTTP mode](#plain-http-mode) below). Plain HTTP asks for a second confirmation.
   - Enter the host names: the IPs or names AI clients use to connect. Connections using any other name are refused; in HTTPS mode these are also the certificate's names. `localhost` and `127.0.0.1` are added automatically.
3. **Start on boot**: if the Docker service is not enabled at boot, asks whether to run `systemctl enable docker`.
4. **Host access**: tick which host users may open `instances/`, `jars/` and `backups/` without root, read-only or read-write; see [Host user access](#host-user-access) below.
5. **Desktop GUI (SSH)**: whether the desktop GUI may connect over SSH (default no). If yes, enter the SSH port (default 3302, also checked for conflicts), then tick the admin keys; see [Desktop GUI](#desktop-gui) below. Answering no, or ticking no key, leaves the feature off and the port closed.
6. **Owner and permissions**: `data/` is given to uid 10001 with mode 700, then the ACLs from step 4 are applied.

The script then builds and starts the container, waits for `/healthz`, copies the CA certificate to `deploy/ca.crt` (HTTPS mode only), prints the SSH server fingerprint when the GUI is enabled (`server fingerprint SHA256:…`, to compare on the GUI's first connection), and finally offers to create a token for each AI. For each token it prints an MCP entry ready to paste, for example into `mcpServers` in Claude Code's `.mcp.json`:

```json
"abmpt": {
  "type": "http",
  "url": "https://192.168.75.206:3301/mcp",
  "headers": {
    "Authorization": "Bearer abmpt_…"
  }
}
```

The URL follows the settings: HTTPS or HTTP by connection type, and the host is the first name in the host name list that is not `localhost` / `127.0.0.1`. The `Authorization` value must start with `Bearer `. This entry holds the token in clear text, so keep the file it goes in out of version control; environment variables work too, see [CLIENT-SETUP.md](CLIENT-SETUP.md).

The script can be run again: pressing Enter keeps the current value, and permissions are fixed again each time.

### Setup screens (gum)

The first time `sudo ./setup.sh` (not `upgrade`) runs in a terminal on a host without `gum`, the script installs it:

1. The system repositories have gum (Debian 13 and later): `apt-get install gum`.
2. They do not (for example Debian 12): it asks whether to add Charm's APT repository (default yes).
   - Yes: following the gum README, it saves `https://repo.charm.sh/apt/gpg.key` as `/etc/apt/keyrings/charm.gpg`, adds `/etc/apt/sources.list.d/charm.list` (with `signed-by` pointing at that key), then runs `apt-get install gum`. Missing `curl`, `gnupg` or `ca-certificates` are installed too. gum then updates with `apt upgrade`.
   - No: it downloads a fixed version (`GUM_VERSION` in the script, currently 2.0.2) for Linux x86_64 or arm64 from GitHub, checks it against the SHA-256 written in the script, and only on a match installs it to `/usr/local/bin/gum`; otherwise nothing is installed. Needs `curl`.
3. Systems without apt go straight to the GitHub download.

If installation fails, the script warns and asks in plain text instead; setup continues as usual. To skip gum, use `sudo ABMPT_SETUP_PLAIN=1 ./setup.sh`. `upgrade` asks nothing and never installs gum.

> **Outbound connections (all HTTPS, only when the related tool is called):**
> - Default plugins from Modrinth (for a Velocity proxy: Velocircon, ViaVersion, ViaBackwards and LuckPerms): `api.modrinth.com`, `cdn.modrinth.com`. If they cannot be reached, the instance is still created, just without the default plugins.
> - PaperMC core jars (`core_jar_download`, "Download from PaperMC" in the GUI): `fill.papermc.io`, `fill-data.papermc.io`.
> - On a Paper server's first start, Paperclip downloads the vanilla server jar from Mojang and patches it (for 1.16.5 from `launcher.mojang.com`), caching the result in the instance's `cache/`. That is Paper's own behaviour and does not go through ABMPT.
> - Java 8 / 11 / 17 / 21 (on first use): `api.adoptium.net`, `github.com`, `release-assets.githubusercontent.com`. Downloads are checked against Adoptium's GPG signature. If these cannot be reached, instances needing those Java versions cannot be created or switched to them.
> - Requests use the User-Agent `ABMPT-MCP/<version> (https://github.com/Sparxilium-Network/ABMPT-MCP)` (PaperMC requires a contact URL).

> **Ports published by Docker bypass ufw / firewalld.** Bound to `0.0.0.0`, both port groups are reachable on every network interface. Binding to the LAN IP only is recommended.

## Upgrading

```sh
cd abmpt
git pull
cd deploy
sudo ./setup.sh upgrade
```

`upgrade` asks no questions. It:

- keeps all settings
- upgrades `.env` to the new format if needed
- fixes permissions
- checks whether the MCP port, the SSH port (with the GUI enabled) and the game ports are used by other programs or containers; if so it stops and explains, without stopping the running service
- rebuilds and restarts the container
- once the service passes its health check, removes ABMPT's own old images (see "Old images and the build cache" below)
- shows disk usage and asks whether to clear the build cache (`upgrade` never clears it when it reads no input)

> **Default port change (`.env` format 5):** the MCP port moved from 3307 to 3301 and the SSH port from 3308 to 3302. Upgrading an older install changes them too: MCP always becomes 3301; SSH only changes if it is still the old default 3308, and custom ports are left alone. Afterwards every AI client's URL must use `:3301`, the desktop GUI's connection must use 3302, and firewall rules must follow. The script reminds you during the upgrade.

Running `sudo ./setup.sh` on a host that is already installed first lets you choose Upgrade or Setup (change settings).

When the container restarts, every server saves and shuts down cleanly first; instances set to autostart are started again one by one afterwards.

### Old images and the build cache

- The service image carries the label `io.abmpt.app=abmpt` (`Dockerfile`). After each rebuild (Upgrade, or the start at the end of Setup), once the service passes its health check, `setup.sh` runs `docker image prune -f --filter label=io.abmpt.app=abmpt`, which only removes old, untagged ABMPT images with that label and leaves every other image on the host alone.
- Images built before the label existed do not carry it and are not removed automatically; list them with `docker image ls -f dangling=true` and remove them yourself.
- At the end it shows the size of the ABMPT images, of `data/`, and of Docker's whole build cache (`docker system df`). The build cache cannot be filtered by label, so clearing it also clears **other projects'** cache on the host; `docker builder prune -f` therefore only runs if you type `y` at the prompt, and the default is no. ABMPT recompiles fully on every upgrade, so keeping the cache does little for its upgrade speed.

> **Compose project name:** `docker-compose.yml` fixes the project name to `abmpt`. Older versions set none, so Compose used the folder name `deploy`; other projects on the host also kept in a `deploy/` folder (GitStatus, for example) were then treated as the same project, causing `Found orphan containers (abmpt)` warnings, their `--remove-orphans` deleting ABMPT's container, and both sharing the `deploy_default` network. When upgrading from such a version, `setup.sh` first stops and removes the old container cleanly (servers save as usual, `data/` is untouched), then creates it under the new project name; the old `deploy_default` network is removed if no other container uses it. If a container named `abmpt` was created from another folder, the script stops and explains instead of touching it.

## Settings (`deploy/.env`)

`setup.sh` creates `.env` from `.env.example`. The file holds no secrets and can be edited by hand; run `sudo ./setup.sh upgrade` afterwards to apply the changes.

| Variable | Default | Description |
|---|---|---|
| `ABMPT_CONFIG_VERSION` | `5` | File format version, managed by setup.sh |
| `ABMPT_BIND_IP` | `0.0.0.0` | Host address the MCP and game ports are published on |
| `ABMPT_MCP_PORT` | `3301` | MCP port. The container listens on the same port so that the URLs in the service's help are right |
| `ABMPT_TLS` | `on` | `on` = HTTPS (self-signed CA); `off` = plain, unencrypted HTTP |
| `ABMPT_TLS_SANS` | `localhost,127.0.0.1` | IPs / host names allowed for connections; in HTTPS mode also written into the server certificate |
| `ABMPT_EULA_ACCEPTED` | `false` | The operator agreed to the EULA. Unless `true`, creating instances is refused |
| `ABMPT_EULA_ACCEPTED_AT` | | Time and account of the agreement |
| `ABMPT_HOST_READERS` | | Host users who may open `instances/`, `jars/` and `backups/` read-only, comma-separated. Used by setup.sh only |
| `ABMPT_HOST_WRITERS` | | Host users who may read and write those three folders, comma-separated. A user in both lists gets read-write. Used by setup.sh only |
| `ABMPT_BOOT_TIMEOUT_SECS` | `600` | Boot timeout in seconds |
| `ABMPT_STOP_TIMEOUT_SECS` | `90` | Seconds to wait for a clean shutdown before killing. Must be shorter than compose's `stop_grace_period` (3 minutes) |
| `ABMPT_AUTOSTART_DELAY_SECS` | `5` | Delay between instances when autostarting |
| `ABMPT_MAX_UPLOAD_MB` | `512` | Size limit for one uploaded file |
| `ABMPT_SSH` | `off` | `on` = let the desktop GUI connect over SSH. Set by step 5 of setup.sh |
| `ABMPT_SSH_PORT` | `3302` | The GUI's SSH port, published on `ABMPT_BIND_IP` |
| `COMPOSE_FILE` | `docker-compose.yml` | With the GUI enabled `docker-compose.yml:docker-compose.ssh.yml`; only the latter publishes the SSH port. Managed by setup.sh |
| `COMPOSE_PATH_SEPARATOR` | `:` | Separator in `COMPOSE_FILE`, always `:` |

The game port range is fixed at 65000–65100 (written both in `docker-compose.yml` and in the image).

## Desktop GUI

The desktop GUI ([ABMPT-GUI](https://github.com/Sparxilium-Network/ABMPT-GUI), a separate repository) runs on your own computer to watch each instance's status, trend charts and log, type console commands, and manage the AI tokens. It connects to the service over SSH (used only to carry MCP; no shell). Building and using it is described in that repository.

- **Enabling**: run `sudo ./setup.sh`, choose Setup and answer yes in step 5. Off by default; while off, the SSH port stays closed.
- **Admin keys**: the list shows the supported keys from `~/.ssh/authorized_keys` (and `authorized_keys2`) of root and every user who can log in on the host, plus the keys currently allowed (ticked by default); other public keys can be pasted in. Ticked keys are written to `data/ssh/admin_keys` (600). Only Ed25519 and ECDSA P-384 / P-521 are accepted; RSA, DSA and P-256 are shown under "Not listed" with the reason. Options in front of a key in `authorized_keys` (such as `from=`) are not applied, and the script warns about them. **Admin keys can only be changed in setup.sh**; the GUI cannot add or remove them.
- **Permissions**: an admin key holder has full control of the service (like an AI token) and can also create and revoke tokens.
- **Encryption**: key exchange only uses the ML-KEM hybrid (`mlkem768x25519-sha256`), ciphers only `chacha20-poly1305` and `aes256-gcm`; only public key login; disconnect after 3 failures; at most 8 connections; disconnect after 15 idle minutes. SSH clients without these algorithms cannot connect.
- **Host key**: the service creates `data/ssh/host_ed25519` the first time it starts with SSH. setup.sh prints its fingerprint at the end, and the GUI shows the same fingerprint on its first connection for you to compare (TOFU); if it changes later, the GUI warns and refuses to connect. Deleting `data/ssh/host_ed25519` creates a new host key, and every GUI has to trust it again.
- **Audit**: GUI actions are logged as `ssh:<key comment>` (the start of the fingerprint when there is no comment). The read-only polling every 3 seconds (instance list, status, log) is not logged.
- **Port**: the SSH port is published on `ABMPT_BIND_IP`; like other Docker-published ports it bypasses ufw / firewalld.

## Token management

```sh
docker exec abmpt abmpt token create claude   # create; the plaintext is printed once
docker exec abmpt abmpt token list
docker exec abmpt abmpt token revoke claude   # effective immediately, other tokens unaffected
```

The server only stores the SHA-256 hash of each token (`data/tokens.json`). To replace a token, revoke it and create it again. The desktop GUI's settings page (AI tokens) can list, create and revoke tokens as well; AI clients connecting over HTTPS do not have these tools.

## TLS certificates

On its first start the service creates these files in `data/tls/`:

- `ca.crt` / `ca.key`: the local CA, valid for 20 years. Keep `ca.key` private.
- `server.crt` / `server.key`: the server certificate covering `ABMPT_TLS_SANS`. It is re-issued automatically when the name list changes or it nears expiry; the CA stays the same, so clients need no changes.

`setup.sh` copies `ca.crt` to `deploy/ca.crt`. It is public information with mode 644; give it to every AI client machine. `docker exec abmpt abmpt ca` also prints it. Client setup is in [CLIENT-SETUP.md](CLIENT-SETUP.md).

## Plain HTTP mode

With `ABMPT_TLS=off` the service uses `http://<host>:3301`, creates and uses no certificates, and clients need not trust a CA.

> **The cost:** tokens, uploaded jars and the content of config files read or written (including database passwords an AI writes) travel over the network in clear text. Anyone on the same network segment can capture a token and then fully control the test servers. Use it only on a trusted development network.

- The service logs a warning when it starts.
- The host name list (`ABMPT_TLS_SANS`) still applies: connections using a name not in it are refused (HTTP 403).
- Switching from HTTPS to HTTP keeps `data/tls/`; switching back reuses the same CA, so clients need no changes.
- To switch: run `sudo ./setup.sh` again and choose Setup, or edit `.env` and run `sudo ./setup.sh upgrade`.

## Data directory (`deploy/data/`)

All state lives in this directory; to back up or move, copy the whole directory.

| Path | Contents |
|---|---|
| `instances/<name>/` | Each instance's server folder (world, plugins, configs, logs) |
| `instances/<proxy>/servers/<name>/` | A Velocity proxy's backend servers. The proxy folder also holds `velocity.toml` and `forwarding.secret` (the modern forwarding secret) |
| `meta/<name>.json` | Instance settings, including the RCON password (mode 600) |
| `jars/` | Server core jars |
| `uploads/` | Uploads waiting to be used, removed after 24 hours |
| `downloads/` | Files prepared by `file_download`, removed after 24 hours |
| `backups/<name>/` | Old versions of config files and plugins. Deleted with the instance |
| `audit/audit.jsonl` | Audit log |
| `cache/modrinth/` | Cache of default plugins downloaded from Modrinth (one folder per sha512); safe to delete at any time |
| `java/<version>/` | Java runtimes downloaded from Adoptium (Java 11 is about 126 MB unpacked); `abmpt-java.json` records the version, SHA-256 and who downloaded it. Can be deleted when no instance uses it; it is downloaded again when needed |
| `tokens.json` | Token hashes |
| `tls/` | CA and server certificate |
| `ssh/` | For the desktop GUI: `admin_keys` (admin keys, written by setup.sh) and `host_ed25519` (the SSH host key) |

## Host user access

`data/` has mode 700, so by default only root and the container user (uid 10001) can open it. To let ordinary host users browse the instance folders directly, run `sudo ./setup.sh`, choose Setup and use the Host access step; or edit `ABMPT_HOST_READERS` and `ABMPT_HOST_WRITERS` (comma-separated) in `.env` and run `sudo ./setup.sh upgrade`.

The Host access step shows one checklist for read-only users and one for read-write users. In gum, move with the arrow keys, tick with `x`, select all with Ctrl+A; afterwards you can type accounts that are not in the list (comma-separated). In text mode the list looks like this, `[*]` meaning selected:

```
  Readers:
     1) [*] alice
     2) [ ] bob
  Numbers to toggle, * = all, - = none, or user names to add (Enter = done):
```

- Type numbers to toggle; several at once work (e.g. `1 3`).
- `*` selects every user in the list, `-` clears them all.
- Type a user name to add an account not in the list, such as one without a login shell. Nonexistent accounts and root are refused.
- Press Enter on its own to finish.
- The list shows the host's ordinary login accounts (UID between `UID_MIN` and `UID_MAX` in `/etc/login.defs`, shell not `nologin` / `false`) and the accounts already in the lists.

| Access | Allows |
|---|---|
| Read-only | Browsing and copying files in `instances/`, `jars/` and `backups/` |
| Read-write | Also changing, adding and deleting files in those three folders |

How it works, and its limits:

- POSIX ACLs are used, so the host needs the `acl` package (`setfacl`) and a file system with ACL support (ext4 and xfs have it by default). Not needed while the lists are empty.
- On `data/` itself these users get list and traverse (r-x) permission, so a file browser (for example Windows Explorer over Samba) can open it. They see the names of everything there, but `tokens.json`, `tls/`, `ssh/`, `meta/`, `uploads/`, `downloads/`, `audit/`, `cache/` and `java/` stay accessible to the container user only; the service resets those folders to 700 every time it starts.
- The three folders have default ACLs, so files the servers create later (worlds, logs, new instances) get them too. Files created by read-write users remain readable and writable by the service.
- Every setup.sh run (including `upgrade`) clears the ACLs on those three folders and rebuilds them from the lists, so a user removed from a list loses access immediately.
- **Both levels can see secrets in clear text**: `rcon.password` in `server.properties`, database passwords in plugin configs and so on. Only add users you trust.
- **Read-write access bypasses the service's locks and audit log.** Editing files while a server runs may be overwritten by the server or corrupt the world. Stop the instance before editing, and prefer the MCP tools when possible.

## Moving to another host

1. In `deploy/` on the old host, run `docker compose down` and wait for every server to save and shut down.
2. Copy the whole project directory (including `deploy/data/` and `deploy/.env`) to the new host, keeping file owners, e.g. with `sudo rsync -a`.
3. On the new host run `sudo ./setup.sh`, choose Setup, and update the bind address and host names. If user names differ on the new host, update the Host access lists too (the ACLs are rebuilt from the lists, so `rsync -A` is not needed).

## Audit log

Each line of `data/audit/audit.jsonl` is one JSON record with these fields:

- `ts`: time
- `agent`: the AI, as identified by its token
- `instance`: the instance acted on
- `action`: what was done
- `detail`: a summary of the arguments
- `ok`: whether it succeeded
- `result`: a summary of the result

Tokens, RCON passwords and the content written to config files never appear in the log.
