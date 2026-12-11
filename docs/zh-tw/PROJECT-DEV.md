# 開發說明

> 最後修改：2026-12-12 ｜ 基於 commit：`206fc37`

[English](../PROJECT-DEV.md) ｜ 繁體中文

相關文件：[部署與維運](DEPLOY.md)、[設定 AI 用戶端](CLIENT-SETUP.md)、[MCP 工具一覽](MCP-TOOLS.md)。新增或修改工具時，要同步更新 MCP-TOOLS.md（兩種語言）。需求來源：[`mcp-server-requirements.md`](../../mcp-server-requirements.md)。

文件有兩種語言：英文在 `README.md` 與 `docs/*.md`，繁體中文在 `README.zh-TW.md` 與 `docs/zh-tw/*.md`，修改時兩邊一起改。

## 架構

單一 Docker 容器，內含一個 Rust 執行檔 `abmpt`：

```
AI 用戶端 ──HTTPS:3301──► axum   （ABMPT_TLS=off 時為純 HTTP）
                           ├─ /healthz           （不需驗證）
                           ├─ /mcp    Streamable HTTP MCP（rmcp）  ┐
                           ├─ PUT /upload  jar 上傳                  │ Bearer token
                           └─ GET /download/{id}  下載暫存檔          ┘ 中介層驗證
abmpt-gui（桌面）──SSH:3302──► russh，子系統 abmpt-mcp：MCP（同一組工具 + token_*，身分 ssh:<金鑰註解>）
                                    子系統 abmpt-upload：jar 上傳（同 PUT /upload）
                                    子系統 abmpt-download：取回 file_download 的暫存檔（同 GET /download）
                                    │
                               Manager ──► java 子程序 × N（Paper／Folia／Velocity）
                                    │            ▲ stdin "stop"、stdout 解析
                                    └── RCON（127.0.0.1，容器內；Velocity 經 Velocircon 插件）
```

- 伺服器是 `abmpt` 的子程序。服務會從 stdout 偵測 `Done (…)!`（Paper 後面接 `For help`，Velocity 沒有）判斷開機完成，並以 stdin `stop` 正常關機，逾時才 kill。
- 主控台指令走 RCON。RCON 埠與密碼只存在 `meta/<name>.json`，所有輸出都會經過 `Redactor` 清除。
- SSH 只在 `ABMPT_SSH=on` 且 `data/ssh/admin_keys` 有支援的金鑰時啟動（`ssh::SshService::spawn`），見下方 [GUI](#gui)。
- `ABMPT_TLS=off` 時不呼叫 `tls::ensure`，改用 `axum_server::bind`；`ABMPT_TLS_SANS` 在兩種模式下都是 MCP 端點允許的 Host 名稱。給 AI 的上傳說明（`mcp::upload_help`）會依模式切換 `https`／`http` 與 `--cacert`。
- `enable-query`、`management-server-enabled` 每次開機強制為 `false`（`properties::FORCED_PROPS`），因為所有實例共用容器的網路，這些額外的埠會互相衝突。
- `setup.sh` 可以用 POSIX ACL 讓主機使用者開啟 `instances/`、`jars/`、`backups/`（`DataPaths::shared_dirs`），這時資料根目錄對他們有穿過權限。因此 `DataPaths::ensure` 每次啟動都把其他資料夾（`private_dirs`）設為 700；`tokens.json`、`meta/*.json`、TLS 私鑰另外是 600。在資料根目錄新增資料夾時，要加進 `private_dirs` 或 `shared_dirs`，並同步 `setup.sh` 的 `find ... ! -name` 清單。
- 每次開機前，服務會強制寫入 `server.properties` 中受管理的欄位（`server-port`、`server-ip`、`enable-rcon`、`rcon.port`、`rcon.password`）。初始化時把 `server-ip` 設為 `127.0.0.1`，讓玩家連不進來。Velocity 代理改寫 `velocity.toml`，見下方 [Velocity](#velocity)。

## 目錄

| 路徑 | 內容 |
|---|---|
| `src/` | 服務程式碼（見下表） |
| `gui/` | 桌面 GUI（Slint），獨立的 Cargo 專案，見 [GUI](#gui) |
| `Dockerfile` | 多階段建置：先用 Rust 編譯，再以 Temurin 25 JRE 作為執行映像，使用者 uid 10001 |
| `deploy/docker-compose.yml` | 部署用 compose，build context 為 `..`，專案名稱固定為 `abmpt`（與 `setup.sh` 的 `PROJECT` 一致） |
| `deploy/docker-compose.ssh.yml` | 啟用 GUI 時疊加：設 `ABMPT_SSH=on` 並發佈 SSH 埠。由 `.env` 的 `COMPOSE_FILE` 選用 |
| `deploy/setup.sh` | 互動式安裝與升級（`setup`／`upgrade` 模式），寫入 `deploy/.env` |
| `deploy/.env.example` | `.env` 範本，帶 `ABMPT_CONFIG_VERSION` |

`.env` 新增或改名設定時，要提高 `setup.sh` 的 `CONFIG_VERSION` 與 `.env.example` 的 `ABMPT_CONFIG_VERSION`，並在 `setup.sh` 的升級迴圈加入就地修改舊檔案的步驟。

## 模組

| 檔案 | 職責 |
|---|---|
| `src/main.rs` | CLI：`serve`、`token create/revoke/list`、`ca` |
| `src/config.rs` | 環境變數設定與資料目錄配置 |
| `src/server.rs` | axum 路由、TLS 或純 HTTP、上傳端點、優雅關機 |
| `src/upload.rs` | 接收上傳的 jar（檢查、暫存、稽核），HTTP `PUT /upload` 與 SSH `abmpt-upload` 共用 |
| `src/mcp.rs` | MCP 工具定義，以及稽核與鎖的包裝；`admin_tool_router` 是只給 SSH 的 token 工具 |
| `src/ssh.rs` | GUI 用的 SSH 伺服器（russh）：演算法限制、管理金鑰、主機金鑰、`abmpt-mcp`、`abmpt-upload`、`abmpt-download` 子系統 |
| `src/auth.rs` | token 雜湊儲存、驗證中介層 |
| `src/audit.rs` | JSONL 稽核紀錄 |
| `src/tls.rs` | 本地 CA 與伺服器憑證產生 |
| `src/instance/mod.rs` | 實例註冊、建立／刪除、開機排隊、開關機、初始化、主控台 |
| `src/instance/process.rs` | Java 子程序監控（輸出、就緒、結束、kill） |
| `src/instance/files.rs` | 列出、讀寫設定檔，log 查詢 |
| `src/instance/plugins.rs` | 插件部署、移除、退回 |
| `src/instance/properties.rs` | `server.properties` 參數清單（型別、範圍、生效時機）、驗證、Java properties 轉義 |
| `src/instance/download.rs` | `file_download`：路徑檢查、不跟隨符號連結的資料夾走訪、文字檔遮蔽、zip 打包、下載暫存與 24 小時清除 |
| `src/instance/velocity.rs` | Velocity：`velocity.toml` 的服務管理欄位（toml_edit，保留註解）、後端 `paper-global.yml` 的 modern 轉發設定 |
| `src/instance/stats.rs` | `instance_stats`：讀 `/proc/<pid>` 的 CPU 時間、RSS、執行緒數，以 RCON `tps` 取得 Paper（`tps`）與 Folia（`region_tps`）的 TPS |
| `src/instance/world.rs` | 世界重設（26.x `dimensions/` 格式與舊版三資料夾格式） |
| `src/store.rs` | 上傳暫存區、伺服器核心 jar 庫 |
| `src/mask.rs` | 敏感值遮蔽與寫回時還原 |
| `src/fsguard.rs` | 路徑限制在實例資料夾內 |
| `src/rcon.rs` | RCON 用戶端 |
| `src/logs.rs` | log 分段與篩選 |
| `src/props.rs` | `server.properties` 編輯 |
| `src/redact.rs` | 從輸出中清除已知機密 |
| `src/jarinfo.rs` | 讀取 `plugin.yml`／`paper-plugin.yml`／`velocity-plugin.json`（`plugin_info_for` 依實例類型選擇，同時支援兩種平台的 jar 才能正確辨識）；從核心 jar 的 `versions.list`（Paper／Folia）、1.17 以前 Paperclip 的 `patch.properties`，或 manifest（Velocity）讀出平台與版本 |
| `src/modrinth.rs` | 建立實例時的預設插件（依平台不同）：查詢 Modrinth、下載、核對 sha512、快取 |
| `src/java.rs` | Java 執行環境：映像內建的與從 Adoptium 按需下載的（API 查詢、大小與 SHA-256、以內建公鑰 `src/keys/adoptium.asc` 驗 GPG 簽章（rpgp）、安全解壓、`abmpt-java.json` 紀錄）；依 Minecraft 版本選 Java |
| `src/fill.rs` | PaperMC Fill API v3：列出版本、挑選 build（預設只取 STABLE）、下載並核對 SHA-256 |

## Velocity

- `InstanceMeta.kind`（`server`／`velocity`）在建立時由核心 jar 決定；`proxy` 記錄後端所屬的代理。舊的 metadata 沒有這兩個欄位，讀取時預設為一般伺服器。
- `Manager::dir` 依 `proxy` 回傳 `instances/<proxy>/servers/<name>`。代理的 `servers/` 由 `Manager::hidden_dir` 標記：所有路徑解析都要呼叫 `fsguard::check_hidden`，資料夾走訪要用 `fsguard::is_hidden` 跳過。新增會讀寫實例檔案的功能時要一併處理。
- 開機前 `apply_managed_props` 依類型處理：伺服器寫 `server.properties`（後端固定綁 127.0.0.1，並寫 `paper-global.yml` 的 `proxies.velocity`）；代理寫 `velocity.toml`。
- Velocity 不接受 `--nogui`，開機完成訊息是 `Done (x.xxs)!`（沒有 `For help`），見 `process.rs`。
- Velocircon 的設定以環境變數 `VELOCIRCON__*` 傳入（`Manager::child_env`），密碼不寫到磁碟。它是非同步執行指令，會先回應 RCON 的哨兵封包，所以代理改用 `rcon::exec_async_server`（不送哨兵，收到回覆後再等 300 ms 收尾）。
- `forwarding.secret` 沒有文字副檔名，`file_download` 以 `SECRET_FILES` 把它當文字檔處理，才會經過遮蔽，不會原樣送出。

## 並行規則

- 同一個實例上會改變狀態的操作（初始化、開關機、重啟、部署、退回、移除插件、寫檔、修改設定、重設世界、刪除），都要先取得 `Instance::acquire` 鎖。後到的請求會直接收到錯誤，內容說明是誰在進行什麼操作，不會排隊等待。
- 不同實例的開機由 `boot_queue` 依序執行，後到的請求會等待。
- 讀取狀態用的 RCON 指令（`list`、`glist`、`tps`）經過 `Manager::status_rcon`，結果依（實例、指令）保留 10 秒（`STATUS_CACHE_TTL`）。Paper 每次 RCON 連線會在 log 寫兩行，GUI 又每幾秒輪詢一次，不快取的話 log 會被洗掉。
- 建立與刪除實例由 `registry_lock` 序列化，避免名稱或遊戲埠衝突。

## SSH（服務端）

- `src/ssh.rs`：russh 0.65（`ring`，不用 aws-lc）。`Preferred` 只列 `mlkem768x25519-sha256`（加上 ext-info 與 strict-kex 擴充）、`chacha20-poly1305`／`aes256-gcm`、Ed25519 主機金鑰、不壓縮。只接受公鑰登入，金鑰限 Ed25519、ECDSA P-384／P-521（`is_supported`）。
- `admin_keys` 每次登入都重新讀取，setup.sh 改完不必重啟服務。身分為 `ssh:<註解>`（去掉控制字元、最多 64 字），沒有註解時用指紋前段。
- 每條連線最多一個 `abmpt-mcp` channel，另外 `abmpt-upload` 與 `abmpt-download` 合計可以同時開 2 個（`MAX_TRANSFERS`；尚未要求子系統的 channel 最多 2 個）；其他子系統、shell、exec、pty、轉發都拒絕。子系統把 channel 轉成串流，交給 `SshMcp`（包住 `AbmptMcp::new_admin`）以 rmcp `transport-async-rw` 服務。`SshMcp` 在每個請求的 extensions 放入帶 `Agent` 的 `http::request::Parts`，因為工具以 `Extension<Parts>` 取得身分。
- `abmpt-upload`：用戶端先送一行 JSON `{"filename": "X.jar", "size": N}`（最多 1 KB，30 秒內），接著剛好 N 個位元組，再送 EOF；服務回一行 JSON（與 `PUT /upload` 相同的物件，或 `{"error": …}`）後關閉 channel。宣告的大小超過上限時不讀內容直接回錯誤；實際收到的位元組數與宣告不同視為中斷。檢查與稽核在 `upload::receive`，兩個入口共用；超過 2 分鐘沒有資料就中斷。
- `abmpt-download`：用戶端送一行 JSON `{"download_id": "…"}`（最多 1 KB，30 秒內）；服務回一行 JSON 標頭 `{"filename", "size", "sha256", "kind"}`，接著剛好 size 個位元組後關閉 channel；找不到（或已過期）時只回 `{"error": …}`。稽核動作為 `download`，結果是 `sent` 或實際送出的位元組數。暫存檔與 `GET /download/{id}` 是同一份（`mgr.downloads`）。
- 工具組依通道決定：HTTPS 用 `AbmptMcp::new`（`tool_router`），SSH 用 `new_admin`（`tool_router + admin_tool_router`）。`#[tool_handler(router = self.tool_router)]` 必須指定，否則巨集會用 `Self::tool_router()`，SSH 上就看不到 token 工具。
- 稽核：`mcp::POLL_UNAUDITED` 列出 GUI 輪詢的唯讀工具，身分以 `ssh:` 開頭時不寫入稽核（`is_polling_client`）。token 名稱不能含 `:`，所以 HTTPS 的 token 身分不會被誤判。新增會被輪詢的唯讀工具時要一併加入。`token_create` 自行寫稽核，內容不含 token。
- 測試：`ssh::tests` 以 russh client 跑完整的 ML-KEM 交握與 MCP 呼叫，並確認傳統 kex 與未知金鑰被拒；`upload_over_ssh_next_to_mcp` 在 MCP channel 開著時上傳，並測試位元組不足、檔名不合法、超過上限、標頭錯誤，以及下載不存在的 `download_id`。

## GUI

- `gui/` 有自己的 `Cargo.toml`（含空的 `[workspace]`）與 `Cargo.lock`，Dockerfile 只複製 `src/`，所以服務映像不會編譯 Slint。
- `src/ssh.rs`：russh 用戶端，演算法與服務相同；`Handler::check_server_key` 記下指紋並與已信任的比對，`connect` 依結果回傳 `UnknownHost`／`HostKeyChanged`。之後開 `abmpt-mcp` 子系統，以 rmcp client（`transport-async-rw`）呼叫工具；`Handle::upload` 在同一條連線另開 `abmpt-upload` channel 傳送 jar；`Handle::download` 開 `abmpt-download` channel，先寫到 `<目的檔>.part`，收齊標頭宣告的位元組數才改名，否則回報中斷。`scan_keys`／`inspect_key` 不解密就讀出私鑰的公開資訊；加密的私鑰沒有註解，改讀同名 `.pub`。
- `src/main.rs`：Slint 事件迴圈在主執行緒；另一個執行緒跑 tokio，`worker` 每 3 秒讀 `instance_list`、`instance_stats` 與選取實例的 `logs_tail`、`plugin_list`，結果整理成一般資料後以 `slint::invoke_from_event_loop` 寫進主視窗（Model 只能在 UI 執行緒建立）。連線以 `attempt` 編號，過期的結果丟棄。
- `src/settings_ui.rs`：設定頁（連線、AI tokens、核心 jar、偏好設定、關於）的回呼；設定頁的狀態是 Slint global `SettingsState`，以 `ui.global::<SettingsState>()` 存取，在 UI 執行緒；設定檔與已信任的指紋也只在 UI 執行緒修改。
- `src/window.rs`：無邊框主視窗的拖曳、縮放、最大化與 Windows 11 圓角（`slint::winit_030`，做法同 WHAT Plus）。
- `src/view.rs`：JSON 轉成列表列、資訊欄、圖表路徑（120 × 100 的 SVG path，最新的點在右邊）；有單元測試。
- `src/i18n.rs` 與 `locales/zh-tw.json`、`locales/en-us.json`（做法同 MISF）：key 為 `群組.名稱`（例如 `conn.connected`、`confirm.stop`），參數用具名的 `{name}`。`.slint` 用 `theme.slint` 的 global `T`：`T.get("key")`，有參數時 `T.format("key", ["name", 值, …])`（名稱與值交錯）；`T` 的 `lookup`／`lookup-format` 由 `settings_ui::install_text` 接到 Rust，`T.language` 改變時所有文字重新求值，所以切換語言立即生效。Rust 用 `tr("key")`、`trf("key", &[("name", &值)])`。找不到的 key 先退回 zh-TW，再顯示 key 本身。語言設定仍是 `system`／`zh-TW`／`en`，`system` 依系統語言決定。新增文字時兩個 JSON 都要加；測試檢查兩邊 key 相同、不為空、參數名稱相同，原始碼中出現的 `"群組.名稱"` 都有翻譯，且每個 key 都有用到。不再使用 Slint 的 `@tr` 與 bundled translations。
- `ui/`：`app.slint`（主視窗）、`title_bar.slint`（含「實例／設定」分頁）、`settings.slint`（主視窗內的設定頁 `SettingsPage`）、`scroll_bar.slint`（常駐並排捲軸 `SideScrollBar`，ListView／ScrollView 都關掉內建捲軸改用它）、`theme.slint`。`LogView` 只在 `pinned`（勾選跟隨日誌且停在最底）時，於內容改變後捲到最底。它是一個可選取的 `StyledText`：`view::log_markdown` 每行一個段落，用 `<font color>` 上色，ASCII 標點以反斜線跳脫、行首空白改成不斷行空格，讓文字照原樣顯示。`mouse-drag-pan-enabled: false` 讓滑鼠拖曳不會捲動；因為選取位置無法讀取或移動，有選取時新內容會先保留不顯示。主控台指令是 `view::CmdBlock`，由 `view::merge_log` 放進 log，位置在送出當時最後一行之後；圖表的 `Path` 要設 `fit: fill`。
- 設定檔：`~/.config/abmpt-gui/config.json`（`ABMPT_GUI_CONFIG` 可覆寫），不含任何秘密：私鑰只存路徑，密語不存。
- 插件與設定檔：上傳後呼叫 `plugin_deploy`（`restart=false`），移除與退回也不重啟。設定檔分頁用 `file_list`（depth 5，只留可編輯的副檔名）、`file_read`、`file_write`；載入時去掉 `file_read` 加在最上面的 `# [abmpt]` 說明行（`view::strip_read_note`），編輯器內容只在載入新檔時由 Rust 寫入，避免輪詢蓋掉使用者正在打的字。
- 實例管理：建立（`instance_create`）、重置世界（`world_reset`，`confirm=true`，不備份）、刪除（`instance_delete`）都用 `DialogFrame` 對話框，要輸入實例名稱才能按確定；核心 jar 頁用 `core_jar_list`／`core_jar_import`／`core_jar_delete`，「從 PaperMC 下載」用 `core_jar_versions`（第一次進入頁面才讀）與 `core_jar_download`；新增實例的 Java 下拉送出 `java`（自動時不送）。`server.properties` 分頁：`view::prop_rows` 依 `properties_get` 的 `settable[].type`（`boolean`、`one of: …`、`integer LO..HI`、其他）產生勾選框、下拉、輸入框；只送出改過的欄位（`properties_set`，`restart=false`），成功後重新讀取。下拉選單的值不在選項中時（未設定為空字串）會補進選項第一項，否則 Fluent ComboBox 會警告並清掉選取。ComboBox 只綁 `current-index`，名稱用 `model[index]` 取，同時綁 `current-value` 在開啟時也會出現同樣的警告。
- 截圖：`cargo build --features capture` 後以 `ABMPT_GUI_CAPTURE=<資料夾>` 執行，會存下實例頁與設定頁各頁的 PNG 後結束。另可加 `ABMPT_GUI_CAPTURE_SELECT=<實例>`（選取並截各分頁）、`_ACTION=restart|stop|start`、`_TOKEN=<名稱>`（建立再撤銷）、`_PLUGIN=<jar 路徑>`（上傳兩次、退回、移除）、`_EDIT=<檔案路徑>`（開啟、修改、儲存）、`_ADMIN=<新實例名稱>`（建立、`server.properties` 存不合法值與合法值、重置世界、下載檔案與 `plugins` 資料夾、刪除；搭配 `_ADMIN_CORE=<核心 jar 名稱>`，可加 `_CORE=<jar 路徑>` 先在設定頁上傳該核心、`_DOWNLOAD=<資料夾>` 指定下載位置，兩者都會略過檔案對話框）。對執行中的服務做端對端測試：`ABMPT_E2E_HOST`、`ABMPT_E2E_PORT`、`ABMPT_E2E_KEY` 後執行 `cargo test -- --ignored live_service`。

## 敏感值遮蔽

讀取設定檔時，鍵名符合 password／secret／token／api-key 等字樣的值，以及 URL 中的 `user:pass@`，都會顯示為 `__ABMPT_REDACTED__`。寫入時，仍含佔位字串的行必須與讀出時完全相同，服務才會換回原值；要設定新的密碼，就直接寫入真實值。有遮蔽值時 `file_read` 會在最上面加一行 `# [abmpt] …` 說明；寫入時若第一行是這行（且含佔位字串）就先去掉（`files::strip_read_note`），讀出後原樣寫回不會失敗。

## 開發

```sh
cargo test
cargo clippy --all-targets
docker compose build
cd gui && cargo test && cargo clippy --all-targets
```

建置輸出預設在 `target/` 與 `gui/target/`。想放到別的磁碟時，在專案根目錄與 `gui/` 各放一個 `.cargo/config.toml`：

```toml
[build]
target-dir = "G:/code/ABMPT"   # 兩邊可以用同一個目錄；同時建置時其中一邊會等鎖
```

`.cargo/` 已列入 `.gitignore`，這是個人設定，不會進 Git。Docker 建置只複製 `Cargo.toml`、`Cargo.lock` 與 `src/`，不受影響。

本機開發可以直接執行 `abmpt serve`，需要設定 `ABMPT_DATA_DIR`，並以 `ABMPT_JAVA_25` 指向 java 執行檔。

Java：映像只內建 25（`ABMPT_JAVA_25`）；8、11、17、21 由 `java::Javas` 在需要時下載到 `data/java/<版本>/`。也可以用 `ABMPT_JAVA_<標籤>=<路徑>` 登記其他執行環境，會列為內建（不需下載）。實例 metadata 的 `java` 記錄標籤，開機時以 `Javas::path` 取得路徑；沒有 `abmpt-java.json` 的資料夾視為未安裝。對外請求統一使用 `util::USER_AGENT`。
