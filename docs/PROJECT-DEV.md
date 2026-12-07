# 開發說明

> 最後修改：2026-12-08 ｜ 基於 commit：`2f80e53`

相關文件：[部署與維運](DEPLOY.md)、[設定 AI 用戶端](CLIENT-SETUP.md)、[MCP 工具一覽](MCP-TOOLS.md)。新增或修改工具時，要同步更新 MCP-TOOLS.md。需求來源：[`mcp-server-requirements.md`](../mcp-server-requirements.md)。

## 架構

單一 Docker 容器，內含一個 Rust 執行檔 `abmpt`：

```
AI 用戶端 ──HTTPS:3307──► axum   （ABMPT_TLS=off 時為純 HTTP）
                           ├─ /healthz           （不需驗證）
                           ├─ /mcp    Streamable HTTP MCP（rmcp）  ┐
                           ├─ PUT /upload  jar 上傳                  │ Bearer token
                           └─ GET /download/{id}  下載暫存檔          ┘ 中介層驗證
abmpt tui ──Unix socket──► data/admin.sock：/mcp（同一組工具，身分 human:tui，不需 token）
abmpt-gui（桌面）──HTTPS:3307──► /mcp（和 AI 一樣用 token，另帶 X-Abmpt-Client: gui）
                                    │
                               Manager ──► java 子程序 × N（Paper／Folia／Velocity）
                                    │            ▲ stdin "stop"、stdout 解析
                                    └── RCON（127.0.0.1，容器內；Velocity 經 Velocircon 插件）
```

- 伺服器是 `abmpt` 的子程序。服務會從 stdout 偵測 `Done (…)!`（Paper 後面接 `For help`，Velocity 沒有）判斷開機完成，並以 stdin `stop` 正常關機，逾時才 kill。
- 主控台指令走 RCON。RCON 埠與密碼只存在 `meta/<name>.json`，所有輸出都會經過 `Redactor` 清除。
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
| `deploy/setup.sh` | 互動式安裝與升級（`setup`／`upgrade` 模式），寫入 `deploy/.env` |
| `deploy/.env.example` | `.env` 範本，帶 `ABMPT_CONFIG_VERSION` |

`.env` 新增或改名設定時，要提高 `setup.sh` 的 `CONFIG_VERSION` 與 `.env.example` 的 `ABMPT_CONFIG_VERSION`，並在 `setup.sh` 的升級迴圈加入就地修改舊檔案的步驟。

## 模組

| 檔案 | 職責 |
|---|---|
| `src/main.rs` | CLI：`serve`、`token create/revoke/list`、`ca`、`tui` |
| `src/config.rs` | 環境變數設定與資料目錄配置 |
| `src/server.rs` | axum 路由、TLS 或純 HTTP、上傳端點、優雅關機 |
| `src/mcp.rs` | MCP 工具定義，以及稽核與鎖的包裝 |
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
| `src/tui/mod.rs` | 終端機介面（ratatui）：畫面、按鍵、背景呼叫工具 |
| `src/tui/client.rs` | 透過 admin socket 的 MCP 用戶端（rmcp unix socket transport） |
| `src/jarinfo.rs` | 讀取 `plugin.yml`／`paper-plugin.yml`／`velocity-plugin.json`（`plugin_info_for` 依實例類型選擇，同時支援兩種平台的 jar 才能正確辨識）；從核心 jar 的 `versions.list`（Paper／Folia）或 manifest（Velocity）讀出平台與版本 |
| `src/modrinth.rs` | 建立實例時的預設插件（依平台不同）：查詢 Modrinth、下載、核對 sha512、快取 |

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
- 讀取狀態用的 RCON 指令（`list`、`glist`、`tps`）經過 `Manager::status_rcon`，結果依（實例、指令）保留 10 秒（`STATUS_CACHE_TTL`）。Paper 每次 RCON 連線會在 log 寫兩行，TUI 與 GUI 又每幾秒輪詢一次，不快取的話 log 會被洗掉。
- 建立與刪除實例由 `registry_lock` 序列化，避免名稱或遊戲埠衝突。

## TUI

- `abmpt tui` 只在 Unix 編譯（`#[cfg(unix)]`），在容器內執行。服務啟動時建立 `data/admin.sock`（0600），上面掛另一個 `StreamableHttpService`，允許的 Host 只有 `localhost`，中介層把每個請求標記為 `Agent("human:tui")`。
- 畫面迴圈在 `spawn_blocking` 執行緒中等待鍵盤輸入；工具呼叫以 tokio task 執行，結果經 mpsc channel 回到畫面迴圈。輪詢（每 2 秒）以 `inflight` 避免重複呼叫。
- `mcp::POLL_UNAUDITED` 列出 TUI 與 GUI 輪詢用的唯讀工具，這些呼叫不寫入稽核紀錄（`is_polling_client`：身分是 `human:tui`，或請求帶 `X-Abmpt-Client: gui`）。新增會被輪詢的唯讀工具時要一併加入。
- 測試方式：在容器內安裝 tmux，以 `tmux new-session -d 'abmpt tui'`、`send-keys`、`capture-pane -p` 操作與擷取畫面。

## GUI

- `gui/` 有自己的 `Cargo.toml`（含空的 `[workspace]`）與 `Cargo.lock`，Dockerfile 只複製 `src/`，所以服務映像不會編譯 Slint。
- 連線：rmcp 的 reqwest Streamable HTTP 用戶端，TLS 使用 rustls + ring（與服務相同，Windows 上不需要 cmake／NASM）。指定 CA 檔時以 `tls_certs_only` 只信任該 CA；留空時使用系統憑證儲存區。
- `src/main.rs`：Slint 事件迴圈在主執行緒；另一個執行緒跑 tokio，`worker` 每 3 秒讀 `instance_list`、`instance_stats` 與選取實例的 `logs_tail`，結果整理成一般資料後以 `slint::invoke_from_event_loop` 寫進視窗（Model 只能在 UI 執行緒建立）。開關機與主控台指令以 tokio task 執行，完成後經 channel 回到 worker。
- `src/view.rs`：JSON 轉成列表列、資訊欄、圖表路徑（120 × 100 的 SVG path，最新的點在右邊）；有單元測試。
- `ui/app.slint`：畫面。`LogView` 在 `serial`、`content-height`、`visible-height` 改變時捲到最底（只改 `serial` 時 ListView 的高度還沒更新，捲不到底）。圖表的 `Path` 要設 `fit: fill` 才會填滿。
- 設定檔：`%APPDATA%\abmpt-gui\config.json`（其他平台為 `$XDG_CONFIG_HOME` 或 `~/.config`），只有勾選記住時才存 token。

## 敏感值遮蔽

讀取設定檔時，鍵名符合 password／secret／token／api-key 等字樣的值，以及 URL 中的 `user:pass@`，都會顯示為 `__ABMPT_REDACTED__`。寫入時，仍含佔位字串的行必須與讀出時完全相同，服務才會換回原值；要設定新的密碼，就直接寫入真實值。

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
target-dir = "G:/code/ABMPT"   # gui/ 的設定用另一個目錄，兩邊才能同時建置
```

`.cargo/` 已列入 `.gitignore`，這是個人設定，不會進 Git。Docker 建置只複製 `Cargo.toml`、`Cargo.lock` 與 `src/`，不受影響。

本機開發可以直接執行 `abmpt serve`，需要設定 `ABMPT_DATA_DIR`，並以 `ABMPT_JAVA_25` 指向 java 執行檔。

新增其他 Java 版本時，在映像檔中安裝到另一個路徑，並加上 `ABMPT_JAVA_<版本>` 環境變數。實例 metadata 的 `java` 欄位已預留，目前固定使用預設版本。
