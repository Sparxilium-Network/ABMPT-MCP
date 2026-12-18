# MCP tools

> Last modified: 2026-12-18 | Base commit: `d2508bf`

English | [繁體中文](zh-tw/MCP-TOOLS.md)

The service provides the 30 tools below at `https://<host>:3301/mcp` (`http://` in plain HTTP mode). AI clients get each tool's description and parameter schema automatically when they connect; this document is the overview for people. Client setup is in [CLIENT-SETUP.md](CLIENT-SETUP.md).

See also: [Deployment and operations](DEPLOY.md), [Development guide](PROJECT-DEV.md). The desktop GUI calls the same tools over SSH and has a few extra token management tools (see [the last section](#token-management-desktop-gui-only)); see [ABMPT-GUI](https://github.com/Sparxilium-Network/ABMPT-GUI).

## Typical workflow

For example, "an AI wrote a plugin and tests it on a real server":

1. `core_jar_download` downloads a Paper / Folia jar from PaperMC and stores it as a server core (only needed once). Alternatively upload one with `PUT /upload` and store it with `core_jar_import`.
2. `instance_create` creates an instance. It picks the Java the core's version needs (downloading it from Adoptium first if missing) and by default installs FreedomChat and LuckPerms from Modrinth.
3. Upload the plugin jar (with `upload_url`, or `PUT /upload` with the token) and deploy it with `plugin_deploy`.
4. `instance_initialize` boots the server once so it and its plugins write their config files.
5. Adjust `server.properties` with `properties_set` and other config files with `file_read` / `file_edit`.
6. `instance_start` starts the server.
7. Test with `console_command` and check the result with `logs_tail`.
8. After changing the code, upload again and swap versions with `plugin_deploy` (`restart=true`); if something breaks, `plugin_rollback`.
9. For a clean world, stop the server and run `world_reset`.
10. When the user asks, delete the instance with `instance_delete`.

To test a Velocity network (a proxy with several backends), see [Velocity networks](#velocity-networks) below.

## Common rules

- **Locking**: tools marked 🔒 change an instance's state and lock that instance while they run. Another AI doing such an operation on the same instance at the same time gets an error right away saying who is doing what; calls do not queue.
- **Boot queue**: only one instance boots at a time; later boots wait.
- **Waiting for completion**: start, restart and initialize wait until the server has really finished booting. The first start of a Paper server can take several minutes, so set the client's tool timeout to 15 minutes or more. The boot timeout is 600 seconds by default.
- **Secrets**: replies never contain RCON passwords, tokens or other known secrets.
- **Audit**: every call is recorded in `data/audit/audit.jsonl`: which AI, which instance, what it did, and whether it succeeded.
- **Names**: instance and core jar names may only use `a-z`, `0-9`, `_` and `-`, at most 32 characters, starting with a letter or digit.

## Uploading files (`PUT /upload`)

Jars do not go through tool arguments; they are uploaded with a separate HTTP PUT using the same token:

```sh
curl --fail --cacert ca.crt -H "Authorization: Bearer $ABMPT_TOKEN" \
  --upload-file MyPlugin.jar "https://<host>:3301/upload?filename=MyPlugin.jar"
```

- Returns an `upload_id`, the size and the SHA-256; for plugins also the name and version from `plugin.yml` (or `velocity-plugin.json`).
- The `upload_id` is valid for 24 hours; hand it to `core_jar_import` or `plugin_deploy`.
- The file name must end in `.jar` and the content must be a zip; the size limit is 512 MB by default. The upload is aborted if no data arrives for 2 minutes.
- The desktop GUI uses no token; it uploads through the SSH `abmpt-upload` subsystem instead (see [PROJECT-DEV.md](PROJECT-DEV.md)), with the same result.

### One-time upload URLs (`upload_url`)

So an AI does not have to put its token into a curl command, `upload_url` with `filename` returns a URL that replaces the token for one upload:

```sh
curl --fail --cacert ca.crt --upload-file MyPlugin.jar "https://<host>:3301/upload/once/<ticket>"
```

- The URL works **once**, for that file name only, within **5 minutes**; the reply is the same as above. A used, expired or unknown URL gets 404.
- Until it is used, the URL is a credential: anyone who has it can upload one jar under the caller's name (the audit log records the upload as the agent that called `upload_url`). It cannot call tools or download anything.
- The audit log records the file name, never the URL. At most 64 unused URLs exist at once.

## Downloading files (`file_download` + `GET /download/<id>`)

To bring files from an instance (logs, config files, crash reports, worlds and so on) back to its own computer, an AI first packs them with `file_download`, then downloads them with the same token:

```sh
curl --fail --cacert ca.crt -H "Authorization: Bearer $ABMPT_TOKEN" \
  -o a-20261128-085519.zip "https://<host>:3301/download/<download_id>"
```

- The `file_download` reply includes this command (replace `<host>` with the real address).
- A single regular file is downloaded as is; **more than one path, or a folder, is packed into a zip** with paths relative to the instance folder, named `<instance>-<time>.zip`.
- Downloads are kept in `data/downloads/` and **removed after 24 hours**; until then they can be downloaded again. The `X-Content-SHA256` response header can be used to check them.
- The desktop GUI uses no token; it fetches the same prepared file through the SSH `abmpt-download` subsystem (see [PROJECT-DEV.md](PROJECT-DEV.md)).

## Service information

| Tool | Parameters | Description |
|---|---|---|
| `server_info` | — | Overview of the service: game port range, installed Java versions (`java_runtimes`) and downloadable ones (`java_downloadable`), timeouts, upload limit, how to upload, and the suggested workflow. Call this first when unsure. |
| `java_install` | `version` | Download a Java runtime from Adoptium (Eclipse Temurin JRE 8, 11, 17, 21, 25); see [Java versions](#java-versions) below. Does nothing if it is already there. `instance_create` / `instance_update` also download on their own when needed. |

## Server core jars

| Tool | Parameters | Description |
|---|---|---|
| `core_jar_list` | — | List the stored Paper / Folia / Velocity core jars. |
| `core_jar_versions` | `project` | List the versions PaperMC offers (`paper`, `folia`, `velocity`), newest first: support status, minimum Java, whether it is a pre-release, number of builds. |
| `core_jar_download` | `project`, `version`, `build`, `allow_unstable`, `name` (all optional except `project`) | Download from PaperMC and store it as a core jar, with no upload. See below. |
| `core_jar_import` | `upload_id`, `name` | Store an uploaded jar as a core under the given name, e.g. `paper-1.21.10-120`. Refused if the name already exists. |
| `core_jar_delete` | `name` | Delete a core jar. Refused while an instance uses it; the reply lists those instances. |

### Downloading from PaperMC (`core_jar_download`)

- The source is PaperMC's download service Fill (`fill.papermc.io` API v3, files on `fill-data.papermc.io`). The size and SHA-256 are checked after the download, and the jar must really be the Paper / Folia / Velocity that was asked for.
- **Only STABLE builds by default**: without `build`, the newest STABLE build of the version; without `version`, the newest version that has a STABLE build. PaperMC strongly advises against unstable builds, so set `allow_unstable=true` only when the user asks for one (for example, Paper 26.4 currently only has ALPHA builds).
- The default name is `<project>-<version>-<build>`, e.g. `paper-1-16-5-794`. If that name already holds the same file, the reply says so; a different file under the same name is refused.
- The returned `java` is the Java version `instance_create` will pick for this core.
- The size limit is the upload limit (512 MB by default). Old versions (marked `UNSUPPORTED` by PaperMC) can be downloaded but no longer get security fixes.

### Java versions

- Java 25 is built into the image. Java 8, 11, 17 and 21 are downloaded from Adoptium (Eclipse Temurin JRE) the first time they are needed, into `data/java/<version>/`, and reused after that.
- After the download, the size and SHA-256 are checked, then the GPG signature is verified with the built-in Adoptium signing key (fingerprint `3B04 D753 C905 0D9A 5D34 3F39 843C 48A5 65F8 F04B`); only then is it unpacked. Only download URLs under `github.com/adoptium/` are accepted.
- When `instance_create` gets no `java` (or `auto`), it picks by the core's Minecraft version: 1.12 and older 8, 1.13–1.16 11, 1.17–1.20.4 17, 1.20.5–1.21.x 21, 26.x 25. Velocity and cores whose version cannot be read get the default, 25.
- An existing instance can switch Java with `instance_update`'s `java` (for example set a 1.16.5 instance to `11`); the instance must be stopped.
- Downloads only happen when a tool is called; the service never downloads or updates in the background. To move to a newer patch release, currently delete `data/java/<version>/` and install it again.

## Instance lifecycle

| Tool | Parameters | Description |
|---|---|---|
| `instance_list` | — | List all instances: type (`kind`: `server` is Paper / Folia, `velocity` is a proxy), its proxy (`proxy`, backends only) or its backends (`backends`, proxies only), status, core, game port, memory, autostart, online players, installed plugins. |
| `instance_get` | `name` | Show one instance, with the same fields. |
| `instance_stats` | — | Resource usage: the host's CPU count, load and memory, and for each instance's java process the CPU (since the previous call, 100% = one core; the first call after a start averages since the start), resident memory, thread count and uptime. Running servers also report TPS (from the console `tps` command): Paper as `tps` (1 / 5 / 15 minute averages), Folia as `region_tps` (lowest / median / highest TPS across regions), none for Velocity. RCON results for player counts and TPS are kept for 10 seconds. |
| `instance_create` | `name`, `core_jar`, `memory`, `autostart` (optional, default false), `default_plugins` (optional), `proxy` (optional), `java` (optional) | Create an instance without starting it. For `java` see [Java versions](#java-versions); a needed download happens first, and if it fails nothing is created. The core jar decides the type: a Paper / Folia server or a Velocity proxy. `proxy` puts the new server behind a proxy; see [Velocity networks](#velocity-networks). The game port is assigned automatically. Plugins and default settings are installed by default; see below. The EULA is accepted on the strength of the operator's agreement during setup. `memory` is e.g. `2G` or `1536M`, at least 512M. |
| `instance_initialize` 🔒 | `name` | Boot once and shut down cleanly so the server and all plugins write their config files. Bound to 127.0.0.1 meanwhile, so no player can join. Reports the generated files and boot errors. Can be repeated after deploying new plugins. The instance must be stopped. |
| `instance_update` 🔒 | `name`, `memory`, `autostart`, `core_jar`, `java` (all optional) | Change settings. `memory`, `core_jar` and `java` need the instance stopped and apply on the next start. `java` can be `auto` to choose again for the current core. |
| `instance_start` 🔒 | `name` | Start and wait until booted; reports success and errors during boot. |
| `instance_stop` 🔒 | `name` | Shut down cleanly (saving the world); killed only after a timeout. |
| `instance_restart` 🔒 | `name` | Shut down cleanly and start again; reports both stages. |
| `instance_delete` 🔒 | `name`, `confirm` | **Permanently delete** the instance and all its data (world, plugins, configs, logs, backups). Cannot be undone. `confirm` must be `true`. A running instance is shut down first. Refused for a proxy that still has backends; delete those first. |

### Defaults when creating an instance

**Default plugins**: downloaded from [Modrinth](https://modrinth.com) for the core jar's version and put in `plugins/`.

| `default_plugins` | Result |
|---|---|
| omitted | All of them. Paper / Folia: `freedomchat` ([FreedomChat](https://modrinth.com/plugin/freedomchat)), `luckperms` ([LuckPerms](https://modrinth.com/plugin/luckperms)). Velocity: `velocircon` ([Velocircon](https://modrinth.com/plugin/velocircon), provides the RCON console), `viaversion` ([ViaVersion](https://modrinth.com/plugin/viaversion)), `viabackwards` ([ViaBackwards](https://modrinth.com/plugin/viabackwards)), `luckperms`. ViaVersion / ViaBackwards let clients of other Minecraft versions join through the proxy |
| `[]` | None |
| `["luckperms"]` etc. | Only those listed. An unknown name (including one the platform does not have, such as `freedomchat` on Velocity) is an error, and no instance is created |

- The version and platform are read from the core jar's `META-INF/versions.list` (e.g. `26.3/folia-26.3.jar` → Folia 26.3); only versions matching both the game version and the platform (`paper` or `folia`) are chosen, releases first. Velocity jars are recognised from the manifest and matched by the `velocity` platform only, not by game version.
- Downloads are checked against the sha512 Modrinth publishes and cached in `data/cache/modrinth/`, so later instances do not download the same file again. Looking up versions still needs Modrinth.
- If a download fails (Modrinth unreachable, no matching version, core version unreadable), **the instance is still created**; `default_plugins[].error` in the reply says why, and the plugin can be installed later with `plugin_deploy`.
- Besides the instance, the reply has `default_plugins` (installed or not, version, file name or error for each) and a `note`.

**Default `server.properties`**:

| Key | Value | Why |
|---|---|---|
| `online-mode` | `false` | Test clients can log in with any name, without a paid account |
| `enforce-secure-profile` | `false` | Goes with offline mode: signed chat is not required |
| `difficulty` | `peaceful` | No hostile mobs to disturb tests |

These are only initial values and are not enforced; change them with `properties_set` before the first start. Note that in 26.x the difficulty is stored in the world once it is generated; to change it later use the `/difficulty` command or `world_reset`.

Instance statuses: `created` (new, never started), `stopped`, `initializing`, `starting`, `running`, `stopping`.

## Velocity networks

One [Velocity](https://papermc.io/software/velocity) proxy connects several Paper / Folia backends for testing cross-server plugins. Folder layout:

```
instances/
  server-0/                     a standalone server
  velocity-1/                   the proxy (velocity.toml, plugins/, forwarding.secret)
    servers/
      velocity-1-server0/       backends
      velocity-1-server1/
```

Steps:

1. Download Velocity with `core_jar_download` (`project=velocity`), or upload it and `core_jar_import`, for example as `velocity-431`.
2. Create the proxy with `instance_create`: `{"name": "velocity-1", "core_jar": "velocity-431", "memory": "512M"}`.
3. Create each backend with `instance_create` plus `proxy`: `{"name": "velocity-1-server0", "core_jar": "folia-263", "memory": "2G", "proxy": "velocity-1"}`.
4. `instance_initialize` and `instance_start` each of them, **backends first, then the proxy**. Every instance is started and stopped on its own; there is no group command.
5. Players connect to the proxy's game port (the proxy's `game_port` in `instance_list`).

What the service manages:

- **The proxy's `velocity.toml`**: on creation it writes `online-mode = false` and `force-key-authentication = false` (changeable later). Before every start it enforces `bind` (the proxy's game port), `player-info-forwarding-mode = "modern"`, `forwarding-secret-file` and `[servers]` (exactly this proxy's backends, at `127.0.0.1:<port>`). The order in `try` can be edited and is kept; entries in `[forced-hosts]` pointing at servers that no longer exist are removed.
- **Forwarding secret**: a random `forwarding.secret` is generated with the proxy and written into each backend's `config/paper-global.yml` before it starts (`proxies.velocity`: `enabled: true`, `online-mode: false`, `secret`). Like other secrets it never appears in tool replies. Only modern forwarding is supported, not BungeeCord / legacy.
- **Backends listen on 127.0.0.1 only**: players can only enter through the proxy. A backend's `server.properties` defaults are the same as a standalone server's.
- **Restart the proxy after adding or removing a backend** so it updates `[servers]`.
- **Console**: Velocircon gets the RCON port and password from environment variables, so the password is never written to `plugins/velocircon/rcon.yml`. Without it (create the proxy with `default_plugins: []`), `console_command` over RCON returns an error; use `via: "stdin"` and read the output with `logs_tail`.
- **Folder isolation**: `file_list`, `file_read`, `file_download` and the like on a proxy cannot see or touch `servers/`; work on a backend's files under the backend's own name.
- **Tools that do not apply to a proxy**: `properties_get`, `properties_set`, `world_reset`. Change the proxy's settings in `velocity.toml` with `file_read` / `file_edit`.
- A proxy can only be deleted after all its backends.

## World

| Tool | Parameters | Description |
|---|---|---|
| `world_reset` 🔒 | `name`, `confirm`, `dimensions`, `seed` (last two optional) | Paper / Folia only. **Permanently deletes** world data, **without a backup**; it is generated again on the next `instance_start`. The instance must be stopped and `confirm` must be `true`. |

- **Full reset** (no `dimensions`): deletes the whole world, including `level.dat` (seed, game rules, time) and the player data stored in the world. `seed` sets the new world's seed by writing `level-seed` in `server.properties`; an empty string means random.
- **Partial reset** (`dimensions` is a combination of `overworld`, `nether`, `end`): deletes only the terrain, entities, POI and similar data of those dimensions, which are generated again with **the original seed**, so `seed` cannot be combined with it. New terrain is only generated when a player enters the area.
- The world folder follows `level-name` in `server.properties` (default `world`). Two layouts are supported:
  - Minecraft 26.x and later: every dimension is in `world/dimensions/minecraft/{overworld,the_nether,the_end}`. A partial reset keeps each dimension's `paper-world.yml`, `world_gen_settings.dat` (generation settings) and `game_rules.dat` (game rules).
  - Older Paper / Folia: three folders `world`, `world_nether` and `world_the_end`; a partial reset deletes the whole matching folder.
- A full reset also deletes each dimension's `paper-world.yml` (listed in `deleted_config` in the reply); they are created again with default values on the next start. World settings that should last are better kept in `config/paper-world-defaults.yml`.
- `plugins/`, `config/`, `server.properties` and other server settings are not touched.
- Safety limits: `level-name` must be a plain folder name; symbolic links, and folders that do not look like world data (for example if `level-name` was changed to `plugins`), are skipped, not deleted.

## Console and logs

| Tool | Parameters | Description |
|---|---|---|
| `console_command` | `name`, `command`, `via`, `colors` | Run a console command (without `/`) on a running instance; returns the output with colour codes removed. By default (`via: "rcon"`) it runs through RCON inside the container, so the AI needs no password. `stop` and `restart` (on Velocity `shutdown`, `end`, `stop`) are refused; use the matching tools. Velocity has no RCON of its own and needs the Velocircon plugin (installed by default) for RCON. RCON only returns what the command prints while it runs: a reply sent later (for example the link from `lp editor` / `lpv editor`) is lost. `via: "stdin"` writes the command to the server's console input instead and returns at once; the console is then the sender, so all output, including later replies, goes to the log (read it with `logs_tail`), and it also works on a proxy without Velocircon. One line per call; line breaks and other control characters are refused. `colors: true` keeps the `§` colour codes in the RCON reply (used by the desktop GUI). |
| `logs_tail` | `name`, `lines`, `level`, `plugin`, `contains`, `colors` (all but `name` optional) | Read the latest entries of `logs/latest.log`. `lines` defaults to 100, at most 1000; a stack trace counts as one entry. `level` can be `all`, `info`, `warn`, `error` (the lowest level shown). `plugin` keeps one plugin's entries; `contains` keeps entries containing some text (case-insensitive). `colors: true` (used by the desktop GUI): while the instance runs, entries come from its live console output (the last 1000 lines) with ANSI colours, and the first line reads `# console: …` instead of `# logs/latest.log: …`; otherwise the file is read as usual. `latest.log` itself has no colours. |

## Plugins

| Tool | Parameters | Description |
|---|---|---|
| `plugin_list` | `name` | List installed plugins and the old versions kept as backups for each. |
| `plugin_deploy` 🔒 | `name`, `upload_id`, `restart` (optional, default false) | Put an uploaded plugin in `plugins/`. If a plugin with the same name is installed (by plugin name, see below), the old jar is moved to the backups. With `restart=true` a running instance is restarted and the reply says whether the plugin loaded. |
| `plugin_remove` 🔒 | `name`, `plugin` | Remove a plugin from `plugins/`. The jar is kept as a backup and the config folder is left alone. It is unloaded on the next restart. |
| `plugin_rollback` 🔒 | `name`, `plugin`, `restart` (optional) | Switch back to the latest backup; the current version becomes the backup, so rolling back twice swaps back. |

The `plugin` parameter is the plugin name from `plugin.yml` (e.g. `LuckPerms`), not the file name; for Velocity plugins it is the `id` from `velocity-plugin.json` (e.g. `luckperms`, `velocircon`). A jar for both platforms (such as ViaVersion) is named by its `id` on a proxy (`viaversion`) and by its `plugin.yml` name on Paper / Folia (`ViaVersion`). Paper plugins can only be deployed to Paper / Folia and Velocity plugins only to a proxy; the wrong kind is refused.

## server.properties

Paper / Folia only; a Velocity proxy returns an error.

| Tool | Parameters | Description |
|---|---|---|
| `properties_get` | `name` | List the keys an AI may change: current value, type or allowed values, when the change takes effect, and a description. Also lists keys the service manages (not changeable) and the other keys in the file. Sensitive values are masked. |
| `properties_set` 🔒 | `name`, `values`, `restart` (optional, default false) | Change several keys at once, e.g. `{"difficulty": "hard", "view-distance": 12}`. Every value is validated first (type, range, allowed values); if any is invalid **nothing is written** and all errors are listed. The old file is backed up before writing. With a running instance and `restart=true` the server is restarted so the settings take effect. |

Changeable keys (54; `properties_get` has the full list and descriptions):

- **Game**: `motd`, `difficulty`, `gamemode`, `force-gamemode`, `hardcore`, `pvp`, `allow-flight`, `allow-nether`, `spawn-animals` / `spawn-monsters` / `spawn-npcs`, `spawn-protection`, `enable-command-block`, `max-players`, `player-idle-timeout`, `op-permission-level`, `function-permission-level`
- **Connections and access**: `online-mode`, `white-list`, `enforce-whitelist`, `enforce-secure-profile`, `prevent-proxy-connections`, `accepts-transfers`, `hide-online-players`, `enable-status`, `log-ips`, `broadcast-console-to-ops`, `broadcast-rcon-to-ops`, `rate-limit`
- **Performance**: `view-distance`, `simulation-distance`, `entity-broadcast-range-percentage`, `max-tick-time`, `network-compression-threshold`, `max-chained-neighbor-updates`, `sync-chunk-writes`, `region-file-compression`, `use-native-transport`, `pause-when-empty-seconds`, `max-world-size`
- **World generation**: `level-name`, `level-seed`, `level-type`, `generator-settings`, `generate-structures`, `initial-enabled-packs`, `initial-disabled-packs`
- **Resource packs**: `resource-pack`, `resource-pack-sha1`, `resource-pack-id`, `resource-pack-prompt`, `require-resource-pack`
- **Other**: `text-filtering-config`, `bug-report-link`

Some keys were removed in newer versions and are ignored by the server if written (the descriptions say so): `spawn-animals` and `spawn-npcs` were removed in 1.21.2; `pvp`, `allow-nether`, `spawn-monsters` and `enable-command-block` became game rules in 1.21.9 (`pvp`, `allowEnteringNetherUsingPortals`, `spawnMonsters`, `enableCommandBlocks`); change those with `/gamerule` in the console.

When a change takes effect (`effect` in the reply):

- `restart`: on the next start.
- `new_world`: only used when a new world is generated, so it applies after stopping and running `world_reset`. This covers `level-seed`, `level-type`, `generator-settings`, `generate-structures`, `hardcore`, `initial-*-packs`, and `difficulty` (Minecraft 26.x stores the difficulty in the world; for an existing world use the `/difficulty` console command).

Keys that cannot be changed:

- Managed by the service: `server-port`, `server-ip`, `enable-rcon`, `rcon.port`, `rcon.password`.
- Forced off: `enable-query`, `management-server-enabled`. They open extra network ports inside the container that would clash between instances, and Docker does not publish them anyway. They are set back to `false` on every start and cannot be changed with `file_write` / `file_edit` either.

Keys not in the list (`other` in `properties_get`) are not validated; change them with `file_edit` if needed.

## Config files

| Tool | Parameters | Description |
|---|---|---|
| `file_list` | `name`, `path`, `depth` (last two optional) | List files in the instance folder. `depth` is 1–5, default 2. World, log and cache folders are not expanded; at most 500 entries. |
| `file_read` | `name`, `path` | Read a text config file, such as `server.properties`, the Paper configs or `plugins/*/config.yml`. Up to 512 KB. Values whose key names look secret (password, secret, token, any name ending in `key` such as `api-key` or `license-key`, `account-id`, `webhook`, …) are shown as `__ABMPT_REDACTED__`. This goes by key name only and is not a guarantee: do not keep production keys on test servers. The desktop GUI (admin key over SSH) sees the real values; see [Masking and the GUI](#masking-and-the-gui). |
| `file_write` 🔒 | `name`, `path`, `content` | Overwrite a whole config file; the old version is backed up automatically. Up to 1 MB. |
| `file_edit` 🔒 | `name`, `path`, `old_string`, `new_string` | Replace one piece of text in a file; `old_string` must occur exactly once. Safer than `file_write` for small changes. |
| `file_delete` 🔒 | `name`, `path`, `confirm` | Delete a file or folder inside a plugin's data folder (`plugins/<plugin>/…`, or `plugins/<plugin>` itself), e.g. an old `plugins/Matrix/motd/old`. It is copied to `backups/<instance>/files/<time>/` first; folders over 256 MB are refused. Nothing outside `plugins/` can be deleted, jars directly in `plugins/` go through `plugin_remove`, and paths that are or go through a symbolic link are refused. Requires `confirm=true`. |
| `file_download` | `name`, `paths` | Prepare files or folders for download; returns a `download_id` and a download command. See [Downloading files](#downloading-files-file_download--get-downloadid). |

Rules:

- `path` is relative to the instance folder. It cannot contain `..` or lead outside the folder through a symbolic link.
- Only text config files can be written: `yml`, `yaml`, `json`, `json5`, `properties`, `toml`, `conf`, `hocon`, `cfg`, `ini`, `txt`, `xml`, `lang`, `csv`. Use the plugin tools for jars.
- **Download scope**: every `file_download` path goes through the same checks; absolute paths (such as `/etc/passwd` or `/home/user/.ssh`), `..` and symbolic links leading outside the folder are refused. Packing a folder never follows symbolic links; any found are listed in `skipped`. `""` means the whole instance folder. The service's own data (tokens, `meta/` holding the RCON passwords, certificates) is outside the instance folders and cannot be downloaded.
- **Masking in downloads**: text files (extensions `properties`, `yml`, `json`, `log`, `txt` and so on) have password-like values masked as in `file_read`, counted in `masked_values`. A text file over 32 MB cannot be masked and is refused rather than sent as is. Worlds, jars and other binary files are packed as they are. Limits: 2 GB in total (before compression), 50,000 files, 100 paths.
- **Running instances**: downloads work, but world files may be half written. For a consistent world, run `save-all flush` first or stop the server.
- **Masking and the GUI**: config values are masked only for AI agents (HTTPS with a token). On the desktop GUI's SSH channel `file_read`, `file_edit`, `file_download` and `properties_get` show the real values, because the GUI's users own those secrets. ABMPT's own secrets (RCON passwords, AI tokens) are removed on both channels. A download staged without masking is only served over SSH; `GET /download/<id>` answers as if it did not exist.
- **Masked values**: when writing, a line that still contains `__ABMPT_REDACTED__` exactly as it was read keeps its original value; to set a new password, write the real value. The `# [abmpt] …` note `file_read` puts at the top of files with masked values is removed automatically when the content is written back, and never ends up in the file.
- **Managed settings**: `server-port`, `server-ip`, `enable-rcon`, `rcon.port`, `rcon.password`, `enable-query` and `management-server-enabled` in `server.properties` are managed by the service and cannot be changed. For `server.properties`, `properties_set` is the better choice since it validates first.
- Settings changed while the server runs usually need a restart (or the plugin's own reload command) to take effect.

## Token management (desktop GUI only)

These three tools only exist on the desktop GUI's SSH connection (logged in with an admin key). They are not in the tool list of AI clients connecting over HTTPS, so an AI cannot create or revoke tokens itself.

| Tool | Parameters | Description |
|---|---|---|
| `token_list` | — | List token names and when they were created, not the tokens themselves. |
| `token_create` | `name` | Create a token; returns `token` and an `mcp_entry` ready to paste (the same one setup.sh prints). The token appears in clear text only in this reply; the server stores only a hash, and the audit log only says "created token 'name'". Name rules are the same as for instances (1–32 of `a-z`, `0-9`, `_`, `-`). |
| `token_revoke` | `name` | Revoke a token, effective immediately. |
