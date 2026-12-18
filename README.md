<div align="center">

<img src="assets/icons/abmpt-256.png" alt="ABMPT-MCP" width="128" height="128">

# ABMPT-MCP

English | [繁體中文](README.zh-TW.md)

</div>

> Last modified: 2026-12-18 | Base commit: `1dc978b`

> [!WARNING]
> **Do not use in production.** Like XAMPP, this is a convenience tool for development and is not secure enough to serve anyone else. For example: it uses a self-signed certificate (or, if you choose, plain unencrypted HTTP), tokens have no permission levels, an AI can run any console command and edit config files, and servers accept the EULA automatically. Use it only on a trusted development LAN. Do not expose its ports to the internet, and do not use it to run a real game server.

Agent Based Minecraft Plugin Test (ABMPT): lets AI agents test plugin behaviour on real Minecraft servers. After an AI (Claude Code, Codex CLI, Gemini CLI and others) writes a plugin, it can upload the jar, deploy it to a test server, restart, run commands and read the log to check the result on its own, with no one copying jars or operating the server by hand.

The service manages Paper / Folia test servers and Velocity proxies over MCP: create, initialize, start and stop, run commands, read logs, deploy and roll back plugins, edit and download config files, delete. The service keeps the RCON passwords to itself; the AI never sees them.

New instances run in offline mode (`online-mode=false`) on peaceful difficulty, and get FreedomChat and LuckPerms installed from Modrinth for their version (optional). See [MCP tools](docs/MCP-TOOLS.md#defaults-when-creating-an-instance).

You can also build a Velocity network: one proxy plus several backends that can only be reached through it, with modern forwarding set up automatically. The proxy gets Velocircon (for its console), ViaVersion, ViaBackwards and LuckPerms by default. See [Velocity networks](docs/MCP-TOOLS.md#velocity-networks).

Server cores (Paper, Folia, Velocity) can be downloaded by the service straight from PaperMC instead of uploaded. The Java versions older Minecraft releases need (8, 11, 17, 21) are downloaded from Adoptium on first use, with their signature checked. See [Java versions](docs/MCP-TOOLS.md#java-versions).

## Installation

Requires Docker (with Compose).

```sh
git clone <repo> abmpt
cd abmpt/deploy
sudo ./setup.sh
```

> ⚠️ Every Minecraft server this program creates **accepts the [Minecraft EULA](https://aka.ms/MinecraftEULA) automatically**. `setup.sh` shows this first, and installation only continues after you type `yes` to agree.

`setup.sh` walks you through the settings, starts the service and creates a token for each AI. HTTPS with a self-signed CA is the default: afterwards, copy `deploy/ca.crt` to each machine an AI runs on and trust it there. You can choose plain HTTP instead, which skips the certificate setup but sends tokens in clear text.

To upgrade: run `git pull`, then `sudo ./setup.sh upgrade`.

By default only root can open `deploy/data/`. `setup.sh` can let chosen host users open `instances/`, `jars/` and `backups/` without root (read-only or read-write). See [Deployment](docs/DEPLOY.md#host-user-access).

Details:

- [Deployment and operations](docs/DEPLOY.md)
- [Setting up AI clients](docs/CLIENT-SETUP.md)
- [MCP tools](docs/MCP-TOOLS.md)
- [Desktop GUI: ABMPT-GUI](https://github.com/Sparxilium-Network/ABMPT-GUI) (separate repository)

## Usage

Once an AI is connected to `https://<host>:3301/mcp` (`http://` in plain HTTP mode), the `server_info` tool tells it how to use the service. Jars are uploaded with `PUT /upload`, or with a one-time URL from `upload_url` so the AI never handles its token; files inside an instance can be packed with `file_download` and fetched with `GET /download/<id>` (instance folders only).

People can use the desktop GUI on their own computer to watch each instance's status, CPU / memory / TPS trends and log live, type console commands, and manage the AI tokens. The GUI connects over SSH (ML-KEM key exchange only) with an admin key and has to be enabled in step 5 of `setup.sh`. The GUI lives in its own repository, [ABMPT-GUI](https://github.com/Sparxilium-Network/ABMPT-GUI); the server side is described in [Deployment](docs/DEPLOY.md#desktop-gui).
