# Velocity 支援

日期：2026-12-02。在 `feat/Velocity` 分支開發，同日依使用者指示合併到 main（快轉，未 push）。

## 需求

使用者要求在 `feat/Velocity` 分支嘗試支援 Velocity，結構如下：

```
server-0
Velocity-1/Velocity-1-server0
Velocity-1/Velocity-1-server1
server1
```

## 使用者的決定（2026-12-02）

| 問題 | 決定 |
|---|---|
| 資料夾 | 後端放在代理資料夾內：`instances/<proxy>/servers/<backend>/` |
| 主控台 | 一般情況用 [Velocircon](https://modrinth.com/plugin/velocircon)（RCON 插件）；另外提供不裝插件、只看 log 的選項 |
| 轉發 | 只支援 modern。「專案不會支援 spigot 或 bungeecord」 |
| 開關機 | 只能個別操作，沒有群組指令 |

## 設計

- 實例分兩種（`InstanceMeta.kind`）：`server`（Paper／Folia）與 `velocity`，由核心 jar 決定。Velocity jar 沒有 `versions.list`，從 manifest 的 `Main-Class: com.velocitypowered.proxy.Velocity` 辨識。
- 後端用 `instance_create` 的 `proxy` 參數建立，必須是 Paper／Folia jar；代理不能再接到代理後面。
- 後端一律綁 127.0.0.1，玩家只能經由代理進入。遊戲埠仍從同一個範圍分配。
- 代理的 `velocity.toml`：建立時從 jar 內的 `default-velocity.toml` 產生（避免第一次開機綁到預設的 25565），並寫入 `online-mode=false`、`force-key-authentication=false`。每次開機前以 toml_edit 改寫 `bind`、`player-info-forwarding-mode`、`forwarding-secret-file`、`[servers]`、`try`，並清掉 `[forced-hosts]` 中不存在的伺服器（Velocity 會因此拒絕啟動）。其餘內容與註解保留。
- `forwarding.secret` 在建立代理時隨機產生，加入 Redactor。後端每次開機前寫入 `config/paper-global.yml` 的 `proxies.velocity`。第一次開機前檔案還不存在時，只寫這一段，Paper 會補齊其他預設值（實測確認會保留）。
- 預設插件依平台不同：Velocity 是 `velocircon`、`viaversion`、`viabackwards`、`luckperms`（ViaVersion／ViaBackwards 為使用者 2026-12-02 指定）。FreedomChat 在 Modrinth 上沒有 Velocity 版本。查詢 Velocity 插件時不帶 `game_versions`。
- 代理的 `servers/` 對代理的檔案工具隱藏（`file_list`、`file_read`、`file_write`、`file_edit`、`file_download`、初始化的設定檔快照）。原因是後端各自有實例鎖。
- 刪除代理前必須先刪除後端。新增或刪除後端後，要重啟代理才會更新 `[servers]`。
- `properties_get`／`properties_set`／`world_reset` 對代理回錯誤。`plugin_deploy` 會檢查插件平台。

## 多平台插件 jar

ViaVersion、ViaBackwards 的 jar 同時有 `plugin.yml` 與 `velocity-plugin.json`。原本 `plugin_info` 先讀 `plugin.yml`，會把它當成 Paper 插件，在代理上被拒絕。改為 `jarinfo::plugin_info_for(path, velocity)`：代理先讀 `velocity-plugin.json`（名稱是 `id`，例如 `viaversion`），伺服器先讀 `plugin.yml`（例如 `ViaVersion`）。`installed_plugins`、`plugin_deploy`、`plugin_rollback`、Modrinth 下載檢查都依實例類型使用對應的描述檔。

## 實測發現

環境：Velocity 4.3.1（build 45，PaperMC Fill API，sha256 已核對）、Velocircon 1.0.7、Folia 26.3。

- Velocity 不認得 `--nogui`，會直接結束（`UnrecognizedOptionException`）→ 代理不加這個參數。
- 開機完成訊息是 `[INFO]: Done (1.27s)!`，沒有 `For help` → 調整 `DONE_RE`。
- 送 `stop` 到 stdin 可以正常關機（`shutdown` 的別名）。
- Velocircon 支援環境變數 `VELOCIRCON__ENABLE/HOST/PORT/PASSWORD/...` 覆寫設定。改用環境變數之後，磁碟上的 `rcon.yml` 維持預設的 `enable: false`、`password: PASSWORD`，真正的密碼不會落地。
- Velocircon 在另一個執行緒執行指令，會先回應 ABMPT 用來判斷輸出結束的哨兵封包（並記錄 `Unknown request type 0x0`），導致輸出是空的 → 代理改用 `exec_async_server`：不送哨兵，收到第一個回覆後再等 300 ms 收集後續片段。
- `glist` 的輸出是 `0 players are currently connected to the proxy.` → `PLAYERS_RE` 加上這種格式。
- `forwarding.secret` 沒有文字副檔名，第一版 `file_download` 會把它原樣放進 zip（**密鑰外洩**）→ 加入 `SECRET_FILES`，改走遮蔽與 Redactor。修正後重測，zip 中是 `[REDACTED]`。
- `velocity.toml` 的 `forwarding-secret-file = "forwarding.secret"` 因為鍵名含 secret，在 `file_read` 中會被遮蔽。內容只是檔名，影響不大；而且這個鍵每次開機都會被改寫。

## 端到端測試（容器 `abmpt-vtest`，純 HTTP，測完已刪除）

- 建立：代理（Velocircon、LuckPerms-Velocity 5.5.71）、兩台 Folia 後端、一台一般伺服器。錯誤情境都正確拒絕：代理不存在、代理後面接代理、接到非代理的實例、在 Velocity 上指定 `freedomchat`。
- 隔離：代理的 `file_list` 看不到 `servers/`；`file_read servers/...` 被拒絕；`file_read forwarding.secret` 顯示 `[REDACTED]`；zip 中沒有 `servers/` 項目，也沒有密鑰明文。
- 初始化與開機：兩台後端與代理都 `ok`、0 錯誤。後端的 `paper-global.yml` 為 `velocity.enabled: true`；代理的 `[servers]` 正確，`try` 列出兩台後端。
- 主控台：`glist all`、`lpv info` 有完整輸出；`shutdown` 被拒絕；`instance_list` 顯示代理的線上玩家數。
- 連線：從主機對代理做 status ping 成功；後端埠從主機連不到。以自寫的離線登入用戶端連代理後，代理以 modern 轉發連到後端，後端 log 顯示玩家 UUID 與真實 IP，最後因後端 whitelist（26.x 預設）被拒。這證明轉發本身成功，否則後端會回「需要經由 Velocity 連線」。
- 刪除：代理還有後端時拒絕刪除；刪除一台後端並重啟代理後，`[servers]` 與 `try` 只剩另一台。
- 不裝 Velocircon 的代理：可以開關機；`console_command` 回錯誤並建議用 `logs_tail`。
- 插件：Paper 插件部署到代理、Velocity 插件部署到後端，都會被拒絕；在代理上重新部署 Velocircon 並 `restart=true`，load_check 為 `loaded: true`（依據是 `Loaded plugin velocircon 1.0.7 by Lime`）。
- TUI：代理標示 `◆`，後端以 `└` 排在代理下方；左欄加寬，避免長名稱擠歪欄位。
- `cargo test` 39 項通過，clippy 沒有警告。
- 加入 ViaVersion／ViaBackwards 之後（另行測試，未重跑完整容器）：Modrinth 上兩者 5.12.3 正式版的 loaders 含 velocity；以 Temurin 25 容器直接啟動 Velocity 4.3.1，Velocircon、ViaVersion、ViaBackwards 都出現 `Loaded plugin <id> ...`，符合 load_check 的判斷。`cargo test` 40 項（新增多平台 jar 測試）。

## 尚未處理

- 無法把既有的一般伺服器移到代理後面，也無法把後端移出來（需要搬資料夾）。
- 後端的 whitelist 等遊戲設定維持 Paper 預設值；需要的話由 AI 自行用 `properties_set` 調整。
- `.claude/Minecraft-Plugin-Dev-instruct-v3.md`（不進 Git）尚未加入 Velocity 說明。
- 從 Modrinth 自動下載 ViaVersion／ViaBackwards 的流程沒有在完整容器中實測。
- 使用者給的預設清單（viaversion、viabackwards、luckperms）沒有列 Velocircon；目前保留 Velocircon 並已告知，使用者尚未回覆。
