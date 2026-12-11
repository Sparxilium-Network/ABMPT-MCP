# Development guide

> Last modified: 2026-12-12 | Base commit: `206fc37`

English | [繁體中文](zh-tw/PROJECT-DEV.md)

See also: [Deployment and operations](DEPLOY.md), [Setting up AI clients](CLIENT-SETUP.md), [MCP tools](MCP-TOOLS.md). When adding or changing a tool, update MCP-TOOLS.md (both languages) too. Requirements: [`mcp-server-requirements.md`](../mcp-server-requirements.md) (Chinese).

Documentation is kept in two languages: English in `README.md` and `docs/*.md`, Traditional Chinese in `README.zh-TW.md` and `docs/zh-tw/*.md`. Change both together.

## Architecture

A single Docker container with one Rust executable, `abmpt`:

```
AI client ──HTTPS:3301──► axum   (plain HTTP when ABMPT_TLS=off)
                           ├─ /healthz           (no authentication)
                           ├─ /mcp    Streamable HTTP MCP (rmcp)   ┐
                           ├─ PUT /upload  jar uploads              │ Bearer token
                           └─ GET /download/{id}  prepared files    ┘ middleware
abmpt-gui (desktop) ──SSH:3302──► russh, subsystem abmpt-mcp: MCP (same tools + token_*, identity ssh:<key comment>)
                                         subsystem abmpt-upload: jar upload (like PUT /upload)
                                         subsystem abmpt-download: fetch a file_download result (like GET /download)
                                    │
                               Manager ──► java child processes × N (Paper / Folia / Velocity)
                                    │            ▲ stdin "stop", stdout parsing
                                    └── RCON (127.0.0.1, inside the container; Velocity through the Velocircon plugin)
```

- Servers are child processes of `abmpt`. The service detects `Done (…)!` on stdout (followed by `For help` on Paper, not on Velocity) to know a boot finished, shuts down cleanly with `stop` on stdin, and kills only after a timeout. If the process ends before that line, the boot is reported as failed.
- Console commands go through RCON. RCON ports and passwords live only in `meta/<name>.json`, and all output passes through the `Redactor`.
- SSH only starts with `ABMPT_SSH=on` and a supported key in `data/ssh/admin_keys` (`ssh::SshService::spawn`); see [GUI](#gui) below.
- With `ABMPT_TLS=off`, `tls::ensure` is not called and `axum_server::bind` is used instead; in both modes `ABMPT_TLS_SANS` lists the Host names the MCP endpoint accepts. The upload help given to AIs (`mcp::upload_help`) switches `https` / `http` and `--cacert` by mode.
- `enable-query` and `management-server-enabled` are forced to `false` on every start (`properties::FORCED_PROPS`): all instances share the container's network, so those extra ports would clash.
- `setup.sh` can use POSIX ACLs to let host users open `instances/`, `jars/` and `backups/` (`DataPaths::shared_dirs`), which gives them traverse permission on the data root. So `DataPaths::ensure` sets every other folder (`private_dirs`) to 700 on every start; `tokens.json`, `meta/*.json` and the TLS private keys are 600 as well. A new folder in the data root must be added to `private_dirs` or `shared_dirs`, and to the `find ... ! -name` list in `setup.sh`.
- Before every start the service enforces the managed keys in `server.properties` (`server-port`, `server-ip`, `enable-rcon`, `rcon.port`, `rcon.password`). For initialization `server-ip` is set to `127.0.0.1` so players cannot join. Velocity proxies get `velocity.toml` instead; see [Velocity](#velocity) below.

## Layout

| Path | Contents |
|---|---|
| `src/` | Service code (see the table below) |
| `gui/` | Desktop GUI (Slint), a separate Cargo project; see [GUI](#gui) |
| `Dockerfile` | Multi-stage build: compile with Rust, then a Temurin 25 JRE runtime image, user uid 10001 |
| `deploy/docker-compose.yml` | Compose file for deployment; build context `..`, project name fixed to `abmpt` (matching `PROJECT` in `setup.sh`) |
| `deploy/docker-compose.ssh.yml` | Added when the GUI is enabled: sets `ABMPT_SSH=on` and publishes the SSH port. Selected by `COMPOSE_FILE` in `.env` |
| `deploy/setup.sh` | Interactive install and upgrade (`setup` / `upgrade` modes); writes `deploy/.env` |
| `deploy/.env.example` | Template for `.env`, with `ABMPT_CONFIG_VERSION` |

When `.env` gains or renames a setting, raise `CONFIG_VERSION` in `setup.sh` and `ABMPT_CONFIG_VERSION` in `.env.example`, and add a step that updates old files in place to the upgrade loop in `setup.sh`.

## Modules

| File | Responsibility |
|---|---|
| `src/main.rs` | CLI: `serve`, `token create/revoke/list`, `ca` |
| `src/config.rs` | Settings from environment variables and the data directory layout |
| `src/server.rs` | axum routes, TLS or plain HTTP, upload endpoint, graceful shutdown |
| `src/upload.rs` | Receiving uploaded jars (checks, storage, audit), shared by HTTP `PUT /upload` and SSH `abmpt-upload` |
| `src/mcp.rs` | MCP tool definitions and the audit / lock wrappers; `admin_tool_router` holds the SSH-only token tools |
| `src/ssh.rs` | SSH server for the GUI (russh): algorithm limits, admin keys, host key, the `abmpt-mcp`, `abmpt-upload` and `abmpt-download` subsystems |
| `src/auth.rs` | Hashed token store, authentication middleware |
| `src/audit.rs` | JSONL audit log |
| `src/tls.rs` | Local CA and server certificate |
| `src/instance/mod.rs` | Instance registry, create / delete, boot queue, start / stop, initialize, console |
| `src/instance/process.rs` | Java child process supervision (output, readiness, exit, kill) |
| `src/instance/files.rs` | Listing, reading and writing config files; log queries |
| `src/instance/plugins.rs` | Plugin deploy, remove, rollback |
| `src/instance/properties.rs` | The `server.properties` key list (types, ranges, when they take effect), validation, Java properties escaping |
| `src/instance/download.rs` | `file_download`: path checks, folder walks that never follow symbolic links, masking of text files, zip packing, prepared files and their 24-hour cleanup |
| `src/instance/velocity.rs` | Velocity: the service-managed keys in `velocity.toml` (toml_edit, keeps comments) and modern forwarding in each backend's `paper-global.yml` |
| `src/instance/stats.rs` | `instance_stats`: CPU time, RSS and thread count from `/proc/<pid>`, TPS from RCON `tps` for Paper (`tps`) and Folia (`region_tps`) |
| `src/instance/world.rs` | World reset (the 26.x `dimensions/` layout and the older three-folder layout) |
| `src/store.rs` | Upload area, server core jar store |
| `src/mask.rs` | Masking sensitive values and restoring them on write |
| `src/fsguard.rs` | Keeping paths inside the instance folder |
| `src/rcon.rs` | RCON client |
| `src/logs.rs` | Log splitting and filtering |
| `src/props.rs` | `server.properties` editing |
| `src/redact.rs` | Removing known secrets from output |
| `src/jarinfo.rs` | Reading `plugin.yml` / `paper-plugin.yml` / `velocity-plugin.json` (`plugin_info_for` picks by instance type, so jars for both platforms are recognised correctly); reading the platform and version of a core jar from `versions.list` (Paper / Folia), `patch.properties` (Paperclip before 1.17) or the manifest (Velocity) |
| `src/modrinth.rs` | Default plugins when creating an instance (per platform): Modrinth lookup, download, sha512 check, cache |
| `src/java.rs` | Java runtimes: built into the image or downloaded from Adoptium on demand (API lookup, size and SHA-256, GPG signature check with the built-in key `src/keys/adoptium.asc` using rpgp, safe unpacking, `abmpt-java.json` record); choosing Java by Minecraft version |
| `src/fill.rs` | PaperMC Fill API v3: listing versions, choosing a build (STABLE only by default), downloading with a SHA-256 check |

## Velocity

- `InstanceMeta.kind` (`server` / `velocity`) is decided by the core jar at creation; `proxy` records a backend's proxy. Older metadata without these fields is read as a standalone server.
- `Manager::dir` returns `instances/<proxy>/servers/<name>` for backends. A proxy's `servers/` is marked by `Manager::hidden_dir`: every path resolution must call `fsguard::check_hidden`, and folder walks must skip it with `fsguard::is_hidden`. New features that read or write instance files must do the same.
- Before a start, `apply_managed_props` works by type: servers get `server.properties` (backends always bind 127.0.0.1 and get `proxies.velocity` in `paper-global.yml`); proxies get `velocity.toml`.
- Velocity does not accept `--nogui`, and its boot message is `Done (x.xxs)!` (no `For help`); see `process.rs`.
- Velocircon's settings are passed as `VELOCIRCON__*` environment variables (`Manager::child_env`), so the password never touches the disk. It runs commands asynchronously and answers RCON's sentinel packet first, so proxies use `rcon::exec_async_server` instead (no sentinel; after a reply it waits another 300 ms for the rest).
- `forwarding.secret` has no text extension, so `file_download` treats it as text through `SECRET_FILES`; that way it is masked rather than sent as is.

## Concurrency rules

- Every state-changing operation on an instance (initialize, start / stop, restart, deploy, rollback, remove plugin, write file, change settings, reset world, delete) first takes the `Instance::acquire` lock. A later request gets an error right away saying who is doing what; requests do not queue.
- Boots of different instances run one at a time through `boot_queue`; later requests wait.
- Status RCON commands (`list`, `glist`, `tps`) go through `Manager::status_rcon`, and results are kept per (instance, command) for 10 seconds (`STATUS_CACHE_TTL`). Paper writes two log lines per RCON connection and the GUI polls every few seconds, so without the cache the log would be flooded.
- Creating and deleting instances is serialized by `registry_lock` to avoid name or game port clashes.
- Java installs are serialized by a mutex in `Javas`; a second request for the same version finds it installed after waiting.

## SSH (service side)

- `src/ssh.rs`: russh 0.65 (`ring`, not aws-lc). `Preferred` only lists `mlkem768x25519-sha256` (plus the ext-info and strict-kex extensions), `chacha20-poly1305` / `aes256-gcm`, Ed25519 host keys, no compression. Public key login only, limited to Ed25519 and ECDSA P-384 / P-521 (`is_supported`).
- `admin_keys` is read again on every login, so changes from setup.sh need no restart. The identity is `ssh:<comment>` (control characters removed, at most 64 characters), or the start of the fingerprint without a comment.
- Each connection allows at most one `abmpt-mcp` channel, plus up to 2 `abmpt-upload` / `abmpt-download` channels at once (`MAX_TRANSFERS`; at most 2 channels that have not yet requested a subsystem). Other subsystems, shell, exec, pty and forwarding are refused. A subsystem turns the channel into a stream handed to `SshMcp` (wrapping `AbmptMcp::new_admin`), served with rmcp's `transport-async-rw`. `SshMcp` puts an `http::request::Parts` carrying the `Agent` into each request's extensions, because tools take their identity from `Extension<Parts>`.
- `abmpt-upload`: the client sends one JSON line `{"filename": "X.jar", "size": N}` (at most 1 KB, within 30 seconds), then exactly N bytes, then EOF; the service answers with one JSON line (the same object as `PUT /upload`, or `{"error": …}`) and closes the channel. A declared size over the limit gets an error without reading the content; a byte count different from the declared one counts as an interruption. Checks and audit are in `upload::receive`, shared by both entry points; the transfer is aborted after 2 minutes without data.
- `abmpt-download`: the client sends one JSON line `{"download_id": "…"}` (at most 1 KB, within 30 seconds); the service answers with a JSON header line `{"filename", "size", "sha256", "kind"}`, then exactly size bytes, and closes the channel; for an unknown (or expired) id only `{"error": …}`. The audit action is `download`, with `sent` or the number of bytes actually sent as the result. The prepared file is the same one `GET /download/{id}` serves (`mgr.downloads`).
- The tool set depends on the channel: HTTPS uses `AbmptMcp::new` (`tool_router`), SSH uses `new_admin` (`tool_router + admin_tool_router`). `#[tool_handler(router = self.tool_router)]` must be given, or the macro uses `Self::tool_router()` and the token tools disappear over SSH.
- Audit: `mcp::POLL_UNAUDITED` lists the read-only tools the GUI polls; they are not logged for identities starting with `ssh:` (`is_polling_client`). Token names cannot contain `:`, so HTTPS token identities are never mistaken for it. Add new polled read-only tools there too. `token_create` writes its own audit record, without the token.
- Tests: `ssh::tests` runs a full ML-KEM handshake and MCP call with a russh client and checks that classic kex and unknown keys are refused; `upload_over_ssh_next_to_mcp` uploads while an MCP channel is open and tests short data, invalid file names, oversize uploads, bad headers, and downloading an unknown `download_id`.

## GUI

- `gui/` has its own `Cargo.toml` (with an empty `[workspace]`) and `Cargo.lock`; the Dockerfile only copies `src/`, so the service image never compiles Slint.
- `src/ssh.rs`: the russh client, with the same algorithms as the service. `Handler::check_server_key` records the fingerprint and compares it with the trusted one, and `connect` returns `UnknownHost` / `HostKeyChanged` accordingly. It then opens the `abmpt-mcp` subsystem and calls tools with an rmcp client (`transport-async-rw`). `Handle::upload` opens an `abmpt-upload` channel on the same connection to send a jar; `Handle::download` opens an `abmpt-download` channel, writes to `<target>.part` and renames only after receiving the byte count the header declared, otherwise it reports an interruption. `scan_keys` / `inspect_key` read a private key's public details without decrypting it; encrypted keys have no comment, so the `.pub` file of the same name is read instead.
- `src/main.rs`: the Slint event loop runs on the main thread; another thread runs tokio, where `worker` reads `instance_list`, `instance_stats` and the selected instance's `logs_tail` and `plugin_list` every 3 seconds, turns the results into plain data and writes them into the main window with `slint::invoke_from_event_loop` (Models can only be created on the UI thread). Connections are numbered by `attempt`, and stale results are dropped. The log model is only replaced when the log changed.
- `src/settings_ui.rs`: callbacks of the settings page (connection, AI tokens, core jars, preferences, about). Its state is the Slint global `SettingsState`, reached with `ui.global::<SettingsState>()` on the UI thread; the config file and trusted fingerprints are also only changed on the UI thread.
- `src/window.rs`: dragging, resizing and maximizing of the frameless main window, and Windows 11 rounded corners (`slint::winit_030`, the same approach as WHAT Plus).
- `src/view.rs`: JSON to list rows, info panels and chart paths (SVG paths in 120 × 100, newest point on the right); unit tested.
- `src/i18n.rs` with `locales/zh-tw.json` and `locales/en-us.json` (the same approach as MISF): keys are `group.name` (e.g. `conn.connected`, `confirm.stop`), with named `{name}` parameters. `.slint` files use the global `T` from `theme.slint`: `T.get("key")`, or `T.format("key", ["name", value, …])` (names and values alternating) with parameters. `T`'s `lookup` / `lookup-format` are wired to Rust by `settings_ui::install_text`, and all text is re-evaluated when `T.language` changes, so switching languages applies at once. Rust uses `tr("key")` and `trf("key", &[("name", &value)])`. A missing key falls back to zh-TW, then to the key itself. The language setting is still `system` / `zh-TW` / `en`, with `system` following the OS language. Add new text to both JSON files; tests check that both have the same keys, none empty, with the same parameter names, that every `"group.name"` in the source has a translation, and that every key is used. Slint's `@tr` and bundled translations are no longer used.
- `ui/`: `app.slint` (main window), `title_bar.slint` (with the Instances / Settings tabs), `settings.slint` (the in-window settings page `SettingsPage`), `scroll_bar.slint` (the always-visible side scroll bar `SideScrollBar`; every ListView / ScrollView turns off its built-in bar and uses this instead), `theme.slint`. `LogView` only scrolls to the end after the content changes while `pinned` (follow log ticked and scrolled to the bottom). It shows one selectable `StyledText`: `view::log_markdown` makes one paragraph per line, colored with `<font color>`, with ASCII punctuation backslash-escaped and leading spaces turned into no-break spaces so the text shows exactly as written. `mouse-drag-pan-enabled: false` keeps the mouse from panning; new text is held while something is selected, because the selection offsets cannot be read or moved. Console commands are `view::CmdBlock`s placed into the log by `view::merge_log` after the line that was last when they were sent; chart `Path`s need `fit: fill`.
- Config file: `~/.config/abmpt-gui/config.json` (overridable with `ABMPT_GUI_CONFIG`). It holds no secrets: only the private key's path, never the passphrase.
- Plugins and config files: after an upload `plugin_deploy` is called (`restart=false`); remove and rollback do not restart either. The config files tab uses `file_list` (depth 5, editable extensions only), `file_read` and `file_write`. Loading strips the `# [abmpt]` note `file_read` puts at the top (`view::strip_read_note`), and the editor content is only written by Rust when a new file loads, so polling never overwrites what the user is typing.
- Instance management: create (`instance_create`), reset world (`world_reset`, `confirm=true`, no backup) and delete (`instance_delete`) use `DialogFrame` dialogs that need the instance name typed before OK works. The core jar page uses `core_jar_list` / `core_jar_import` / `core_jar_delete`, and "Download from PaperMC" uses `core_jar_versions` (read the first time the page opens) and `core_jar_download`; the Java choice in the create dialog sends `java` (nothing for auto). The `server.properties` tab: `view::prop_rows` turns `settable[].type` from `properties_get` (`boolean`, `one of: …`, `integer LO..HI`, anything else) into check boxes, drop-downs and text fields; only changed fields are sent (`properties_set`, `restart=false`), and the form is read again after a success. When a drop-down's value is not among its options (unset is an empty string), it is added as the first option, otherwise the Fluent ComboBox warns and clears the selection. ComboBoxes only bind `current-index` and take the name from `model[index]`; binding `current-value` as well causes the same warning when opened.
- Screenshots: build with `cargo build --features capture` and run with `ABMPT_GUI_CAPTURE=<folder>`; it saves PNGs of the instances view and every settings page, then exits. Optional: `ABMPT_GUI_CAPTURE_SELECT=<instance>` (select it and capture each tab), `_ACTION=restart|stop|start`, `_TOKEN=<name>` (create, then revoke), `_PLUGIN=<jar path>` (upload twice, roll back, remove), `_EDIT=<file path>` (open, change, save), `_ADMIN=<new instance name>` (create, save invalid and valid `server.properties` values, reset the world, download a file and the `plugins` folder, delete; together with `_ADMIN_CORE=<core jar name>`, plus optional `_CORE=<jar path>` to upload that core on the settings page first and `_DOWNLOAD=<folder>` for downloads, both skipping file dialogs). For end-to-end tests against a running service: set `ABMPT_E2E_HOST`, `ABMPT_E2E_PORT` and `ABMPT_E2E_KEY`, then run `cargo test -- --ignored live_service`.

## Masking sensitive values

When config files are read, values whose keys look like password / secret / token / api-key, and `user:pass@` in URLs, are shown as `__ABMPT_REDACTED__`. On write, a line still containing the placeholder must be exactly as it was read for the service to put the original value back; to set a new password, write the real value. When values were masked, `file_read` adds a `# [abmpt] …` note at the top; on write, a first line like that (containing the placeholder) is removed first (`files::strip_read_note`), so writing back what was read never fails.

## Development

```sh
cargo test
cargo clippy --all-targets
docker compose build
cd gui && cargo test && cargo clippy --all-targets
```

Build output goes to `target/` and `gui/target/` by default. To put it on another disk, add a `.cargo/config.toml` in the project root and in `gui/`:

```toml
[build]
target-dir = "G:/code/ABMPT"   # both can share one directory; concurrent builds wait for the lock
```

`.cargo/` is in `.gitignore`: it is a personal setting and stays out of Git. Docker builds only copy `Cargo.toml`, `Cargo.lock` and `src/` and are not affected.

For local development you can run `abmpt serve` directly, with `ABMPT_DATA_DIR` set and `ABMPT_JAVA_25` pointing at a java executable.

Java: the image only ships 25 (`ABMPT_JAVA_25`); 8, 11, 17 and 21 are downloaded by `java::Javas` into `data/java/<version>/` when needed. Other runtimes can be registered with `ABMPT_JAVA_<label>=<path>` and are listed as built in (no download). An instance's metadata stores the label in `java`, and a start resolves the path with `Javas::path`; a folder without `abmpt-java.json` counts as not installed. All outbound requests use `util::USER_AGENT`.
