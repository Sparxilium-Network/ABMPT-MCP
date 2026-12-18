# MCP 工具一覽

> 最後修改：2026-12-18 ｜ 基於 commit：`d2508bf`

[English](../MCP-TOOLS.md) ｜ 繁體中文

服務在 `https://<主機>:3301/mcp`（純 HTTP 模式為 `http://`）提供以下 30 個工具。AI 連線時會自動取得每個工具的描述與參數格式，本文件是給人看的整理。用戶端的連線設定見 [CLIENT-SETUP.md](CLIENT-SETUP.md)。

相關文件：[部署與維運](DEPLOY.md)、[開發說明](PROJECT-DEV.md)。桌面 GUI 透過 SSH 呼叫同一組工具，另外多了 token 管理工具（見[最後一節](#token-管理只限桌面-gui)），見 [ABMPT-GUI](https://github.com/Sparxilium-Network/ABMPT-GUI)。

## 典型流程

以「AI 寫好插件，在真實伺服器上測試」為例：

1. `core_jar_download` 從 PaperMC 下載 Paper／Folia jar 存成伺服器核心（只需做一次）；也可以 `PUT /upload` 上傳後用 `core_jar_import`。
2. `instance_create` 建立實例，自動選用該版本需要的 Java（沒有就先從 Adoptium 下載），預設會從 Modrinth 安裝 FreedomChat 與 LuckPerms。
3. 上傳插件 jar（用 `upload_url`，或帶 token 的 `PUT /upload`），再用 `plugin_deploy` 部署。
4. `instance_initialize` 開機一次，讓伺服器和插件產生設定檔。
5. `properties_set` 調整 `server.properties`，`file_read`／`file_edit` 調整其他設定檔。
6. `instance_start` 開機。
7. `console_command` 執行指令測試，`logs_tail` 看結果。
8. 改完程式後再上傳，`plugin_deploy`（`restart=true`）換版；有問題就 `plugin_rollback`。
9. 需要乾淨的世界時，停機後 `world_reset`。
10. 使用者要求時，`instance_delete` 刪除實例。

要測試 Velocity 群組（代理伺服器加多台後端），見下方 [Velocity 群組](#velocity-群組)。

## 共通規則

- **鎖定**：標示「🔒」的工具會改變實例狀態，執行期間會鎖住該實例。其他 AI 同時對同一個實例做這類操作時，會立即收到錯誤，內容寫明是誰正在做什麼，不會排隊。
- **開機排隊**：不同實例的開機一次只進行一個，後到的會等待。
- **等待完成**：開機、重啟、初始化都會等伺服器真正開完機才回傳。第一次啟動 Paper 可能要好幾分鐘，用戶端的工具逾時建議設 15 分鐘以上。開機逾時預設 600 秒。
- **機密**：回傳內容中不會出現 RCON 密碼、token 或其他已知的機密。
- **稽核**：每次呼叫都會記錄到 `data/audit/audit.jsonl`，包括哪個 AI、哪個實例、做了什麼、是否成功。
- **名稱**：實例與核心 jar 的名稱只能使用 `a-z`、`0-9`、`_`、`-`，最多 32 個字元，開頭必須是英數字。

## 上傳檔案（`PUT /upload`）

jar 檔不經過工具參數，而是另外用 HTTP PUT 上傳，需要同一組 token：

```sh
curl --fail --cacert ca.crt -H "Authorization: Bearer $ABMPT_TOKEN" \
  --upload-file MyPlugin.jar "https://<主機>:3301/upload?filename=MyPlugin.jar"
```

- 回傳 `upload_id`、大小、SHA-256；如果是插件，也會附上 `plugin.yml`（或 `velocity-plugin.json`）裡的名稱與版本。
- `upload_id` 24 小時內有效，之後交給 `core_jar_import` 或 `plugin_deploy`。
- 檔名必須以 `.jar` 結尾，內容必須是 zip 格式；大小上限預設 512 MB。超過 2 分鐘沒有收到資料就中斷。
- 桌面 GUI 不用 token，改走 SSH 的 `abmpt-upload` 子系統上傳，見 [PROJECT-DEV.md](PROJECT-DEV.md)；結果與這裡相同。

### 一次性上傳網址（`upload_url`）

為了讓 AI 不必把 token 放進 curl 指令，`upload_url` 帶 `filename` 呼叫後，會回傳一個可代替 token 上傳一次的網址：

```sh
curl --fail --cacert ca.crt --upload-file MyPlugin.jar "https://<主機>:3301/upload/once/<ticket>"
```

- 網址只能用**一次**、只能上傳該檔名，**5 分鐘**內有效；回傳內容與上面相同。用過、過期或不存在的網址回 404。
- 使用前，網址本身就是憑證：拿到的人可以用呼叫者的名義上傳一個 jar（稽核紀錄的身分是呼叫 `upload_url` 的 AI）。它不能呼叫工具，也不能下載任何東西。
- 稽核只記錄檔名，不記錄網址。同時最多 64 個未使用的網址。

## 下載檔案（`file_download` + `GET /download/<id>`）

AI 要把實例裡的檔案（log、設定檔、crash report、世界等）拿回自己的電腦時，先呼叫 `file_download` 打包，再用同一組 token 下載：

```sh
curl --fail --cacert ca.crt -H "Authorization: Bearer $ABMPT_TOKEN"   -o a-20261128-085519.zip "https://<主機>:3301/download/<download_id>"
```

- `file_download` 的回傳會直接附上這行指令（`<主機>` 要換成實際位址）。
- 只有一個一般檔案時原樣下載；**超過一個路徑，或路徑是資料夾，就打包成 zip**，zip 內的路徑相對於實例資料夾，檔名為 `<實例>-<時間>.zip`。
- 下載暫存在 `data/downloads/`，**24 小時後清除**；期間可以重複下載。回應標頭 `X-Content-SHA256` 可用來核對。
- 桌面 GUI 不用 token，改走 SSH 的 `abmpt-download` 子系統取回同一份暫存檔，見 [PROJECT-DEV.md](PROJECT-DEV.md)。

## 服務資訊

| 工具 | 參數 | 說明 |
|---|---|---|
| `server_info` | — | 服務概況：遊戲埠範圍、已安裝的 Java 版本（`java_runtimes`）與可下載的版本（`java_downloadable`）、逾時設定、上傳上限、上傳方式與建議流程。不確定怎麼用時先呼叫這個。 |
| `java_install` | `version` | 從 Adoptium 下載 Java 執行環境（Eclipse Temurin JRE 8、11、17、21、25），見下方 [Java 版本](#java-版本)。已經有了就不做任何事。`instance_create`／`instance_update` 需要時也會自己下載。 |

## 伺服器核心 jar

| 工具 | 參數 | 說明 |
|---|---|---|
| `core_jar_list` | — | 列出已儲存的 Paper／Folia／Velocity 核心 jar。 |
| `core_jar_versions` | `project` | 列出 PaperMC 提供的版本（`paper`、`folia`、`velocity`），新的在前：支援狀態、最低 Java、是否為預覽版、build 數。 |
| `core_jar_download` | `project`、`version`、`build`、`allow_unstable`、`name`（除 `project` 外皆選填） | 從 PaperMC 下載並存成核心 jar，不必上傳。見下方說明。 |
| `core_jar_import` | `upload_id`、`name` | 把上傳的 jar 存成指定名稱的核心，例如 `paper-1.21.10-120`。名稱已存在時會被拒絕。 |
| `core_jar_delete` | `name` | 刪除核心 jar。仍有實例使用時會被拒絕，並列出使用中的實例。 |

### 從 PaperMC 下載（`core_jar_download`）

- 來源是 PaperMC 的下載服務 Fill（`fill.papermc.io` API v3，檔案在 `fill-data.papermc.io`），下載後核對大小與 SHA-256，再確認 jar 真的是所要求的 Paper／Folia／Velocity。
- **預設只取 STABLE build**：不填 `build` 時取該版本最新的 STABLE build；不填 `version` 時取最新一個有 STABLE build 的版本。PaperMC 強烈不建議使用不穩定版，只有使用者明確要求時才設 `allow_unstable=true`（例如目前 Paper 26.4 只有 ALPHA）。
- 名稱預設為 `<project>-<版本>-<build>`，例如 `paper-1-16-5-794`。同名且內容相同時直接回報已存在；同名但內容不同會被拒絕。
- 回傳的 `java` 是 `instance_create` 會為這個核心自動選用的 Java 版本。
- 大小上限同上傳（預設 512 MB）。舊版本（PaperMC 標示 `UNSUPPORTED`）也能下載，但不再有安全修補。

### Java 版本

- 映像內建 Java 25。8、11、17、21 第一次需要時從 Adoptium（Eclipse Temurin JRE）下載，存在 `data/java/<版本>/`，之後重複使用。
- 下載後先核對大小與 SHA-256，再用內建的 Adoptium 簽章公鑰（指紋 `3B04 D753 C905 0D9A 5D34 3F39 843C 48A5 65F8 F04B`）驗證 GPG 簽章，通過才解壓。只接受 `github.com/adoptium/` 的下載網址。
- `instance_create` 的 `java` 不填（或填 `auto`）時，依核心的 Minecraft 版本選擇：1.12 以前 8、1.13–1.16 11、1.17–1.20.4 17、1.20.5–1.21.x 21、26.x 25；Velocity 與讀不出版本的核心用預設的 25。
- 已存在的實例可以用 `instance_update` 的 `java` 換版本（例如把 1.16.5 的實例改成 `11`），實例必須停止。
- 下載只在呼叫工具時發生，服務不會自己在背景下載或更新。要換到較新的修補版，目前要刪除 `data/java/<版本>/` 後重新安裝。

## 實例生命週期

| 工具 | 參數 | 說明 |
|---|---|---|
| `instance_list` | — | 列出所有實例：類型（`kind`：`server` 是 Paper／Folia、`velocity` 是代理）、所屬代理（`proxy`，後端才有）或後端清單（`backends`，代理才有）、狀態、核心、遊戲埠、記憶體、是否自動啟動、線上玩家、已安裝的插件。 |
| `instance_get` | `name` | 顯示單一實例，欄位同上。 |
| `instance_stats` | — | 資源用量：主機的 CPU 數、負載、記憶體，以及每個實例 java 行程的 CPU（自上次呼叫以來，100% 為一個核心；開機後第一次為開機以來的平均）、常駐記憶體、執行緒數、執行時間；執行中的伺服器另有 TPS（以主控台 `tps` 取得）：Paper 為 `tps`（1／5／15 分鐘平均），Folia 為 `region_tps`（各區域 TPS 的最低／中位數／最高），Velocity 沒有。玩家數與 TPS 的 RCON 結果會保留 10 秒。 |
| `instance_create` | `name`、`core_jar`、`memory`、`autostart`（選填，預設 false）、`default_plugins`（選填）、`proxy`（選填）、`java`（選填） | 建立實例，不會開機。`java` 見 [Java 版本](#java-版本)，需要下載時先下載再建立，下載失敗就不建立。核心 jar 決定類型：Paper／Folia 伺服器或 Velocity 代理。`proxy` 指定要建立在哪個代理後面，見 [Velocity 群組](#velocity-群組)。遊戲埠自動分配。預設會安裝插件並寫入預設設定，見下方說明。EULA 依安裝時操作者的同意自動接受。`memory` 例如 `2G`、`1536M`，最少 512M。 |
| `instance_initialize` 🔒 | `name` | 開機一次再正常關機，讓伺服器與所有插件產生設定檔。期間綁定在 127.0.0.1，玩家連不進來。回傳產生的檔案與開機錯誤。部署新插件後可以再執行。實例必須是停止狀態。 |
| `instance_update` 🔒 | `name`、`memory`、`autostart`、`core_jar`、`java`（皆選填） | 修改設定。`memory`、`core_jar`、`java` 需要實例停止，下次開機生效。`java` 可填 `auto`，依目前的核心重新選擇。 |
| `instance_start` 🔒 | `name` | 開機並等待完成，回傳成功與否和開機期間的錯誤。 |
| `instance_stop` 🔒 | `name` | 正常關機（會存檔），逾時才強制結束。 |
| `instance_restart` 🔒 | `name` | 正常關機後再開機，回傳兩個階段的結果。 |
| `instance_delete` 🔒 | `name`、`confirm` | **永久刪除**實例與所有資料（世界、插件、設定、log、備份），無法復原。`confirm` 必須是 `true`。執行中的實例會先關機。代理還有後端時會被拒絕，要先刪除後端。 |

### 建立實例時的預設值

**預設插件**：從 [Modrinth](https://modrinth.com) 下載符合核心 jar 版本的插件，放進 `plugins/`。

| `default_plugins` 的值 | 結果 |
|---|---|
| 不填 | 安裝全部。Paper／Folia：`freedomchat`（[FreedomChat](https://modrinth.com/plugin/freedomchat)）、`luckperms`（[LuckPerms](https://modrinth.com/plugin/luckperms)）。Velocity：`velocircon`（[Velocircon](https://modrinth.com/plugin/velocircon)，提供 RCON 主控台）、`viaversion`（[ViaVersion](https://modrinth.com/plugin/viaversion)）、`viabackwards`（[ViaBackwards](https://modrinth.com/plugin/viabackwards)）、`luckperms`。ViaVersion／ViaBackwards 讓其他 Minecraft 版本的用戶端也能經由代理進入 |
| `[]` | 不安裝 |
| `["luckperms"]` 等 | 只安裝列出的；不認得的名稱（包括該平台沒有的，例如在 Velocity 上指定 `freedomchat`）會直接回錯誤，不建立實例 |

- 版本與平台從核心 jar 的 `META-INF/versions.list` 讀出（例如 `26.3/folia-26.3.jar` → Folia 26.3），只挑同時符合遊戲版本與平台（`paper` 或 `folia`）的版本，正式版優先。Velocity jar 從 manifest 辨識，只依平台 `velocity` 挑選，不看遊戲版本。
- 下載後會核對 Modrinth 公布的 sha512，並快取在 `data/cache/modrinth/`，之後建立實例就不必再下載同一個檔案。查詢版本仍需要連上 Modrinth。
- 下載失敗（連不上 Modrinth、找不到符合的版本、讀不出核心版本）時，**實例照樣建立**，回傳的 `default_plugins[].error` 會說明原因，之後可以用 `plugin_deploy` 自行安裝。
- 回傳內容除了實例資訊，還多了 `default_plugins`（每個插件是否安裝、版本、檔名或錯誤）與 `note`。

**預設 `server.properties`**：

| 參數 | 值 | 原因 |
|---|---|---|
| `online-mode` | `false` | 測試用戶端可以用任意名稱登入，不需要正版帳號驗證 |
| `enforce-secure-profile` | `false` | 搭配離線模式，不要求簽章的聊天資料 |
| `difficulty` | `peaceful` | 不生怪，減少測試時的干擾 |

這些只是建立時的初始值，不會強制。第一次開機前可以用 `properties_set` 修改。注意 26.x 的難度在世界生成後就存在世界裡，之後要改請用 `/difficulty` 指令或 `world_reset`。

實例狀態：`created`（剛建立，未開過機）、`stopped`、`initializing`、`starting`、`running`、`stopping`。

## Velocity 群組

用一台 [Velocity](https://papermc.io/software/velocity) 代理串起多台 Paper／Folia 後端，測試跨伺服器的插件。資料夾結構：

```
instances/
  server-0/                     一般伺服器
  velocity-1/                   代理（velocity.toml、plugins/、forwarding.secret）
    servers/
      velocity-1-server0/       後端
      velocity-1-server1/
```

步驟：

1. `core_jar_download`（`project=velocity`）下載 Velocity，或上傳後 `core_jar_import`，例如存成 `velocity-431`。
2. `instance_create` 建立代理：`{"name": "velocity-1", "core_jar": "velocity-431", "memory": "512M"}`。
3. `instance_create` 建立後端，加上 `proxy`：`{"name": "velocity-1-server0", "core_jar": "folia-263", "memory": "2G", "proxy": "velocity-1"}`。
4. 各自 `instance_initialize`、`instance_start`，**先開後端，再開代理**。開關機都是個別操作，沒有群組指令。
5. 玩家連代理的遊戲埠（`instance_list` 中代理的 `game_port`）。

服務管理的部分：

- **代理的 `velocity.toml`**：建立時寫入 `online-mode = false`、`force-key-authentication = false`（之後可以改）。每次開機前強制寫入：`bind`（代理的遊戲埠）、`player-info-forwarding-mode = "modern"`、`forwarding-secret-file`、`[servers]`（就是這個代理的所有後端，位址 `127.0.0.1:<埠>`）。`try` 的順序可以自行修改，會保留；`[forced-hosts]` 中指向不存在伺服器的項目會被移除。
- **轉發密鑰**：建立代理時產生隨機的 `forwarding.secret`，每次後端開機前寫進後端的 `config/paper-global.yml`（`proxies.velocity`：`enabled: true`、`online-mode: false`、`secret`）。密鑰和其他機密一樣不會出現在工具回傳中。只支援 modern 轉發，不支援 BungeeCord／legacy。
- **後端只聽 127.0.0.1**：玩家只能經由代理進入。後端的 `server.properties` 預設值與一般伺服器相同。
- **新增或刪除後端後要重啟代理**，代理才會更新 `[servers]`。
- **主控台**：Velocircon 透過環境變數取得 RCON 埠與密碼，密碼不會寫進 `plugins/velocircon/rcon.yml`。不想裝時建立代理帶 `default_plugins: []`，之後經由 RCON 的 `console_command` 會回錯誤，改帶 `via: "stdin"`，再用 `logs_tail` 看輸出。
- **資料夾隔離**：對代理使用 `file_list`、`file_read`、`file_download` 等工具時，看不到也碰不到 `servers/`；後端的檔案請用後端自己的名稱操作。
- **不適用於代理的工具**：`properties_get`、`properties_set`、`world_reset`。代理的設定請用 `file_read`／`file_edit` 修改 `velocity.toml`。
- 刪除代理前要先刪除它的所有後端。

## 世界

| 工具 | 參數 | 說明 |
|---|---|---|
| `world_reset` 🔒 | `name`、`confirm`、`dimensions`、`seed`（後兩者選填） | 只適用於 Paper／Folia。**永久刪除**世界資料，**不備份**，下次 `instance_start` 時重新生成。實例必須是停止狀態，`confirm` 必須是 `true`。 |

- **完整重設**（不指定 `dimensions`）：刪除整個世界，包括 `level.dat`（seed、遊戲規則、時間）和存在世界裡的玩家資料。可以用 `seed` 指定新世界的 seed，會寫進 `server.properties` 的 `level-seed`；空字串代表隨機。
- **部分重設**（`dimensions` 為 `overworld`、`nether`、`end` 的組合）：只刪除這些維度的地形、實體、POI 等資料，下次以**原本的 seed** 重新生成，所以不能搭配 `seed`。重新生成的地形要等玩家進入該區域才會產生。
- 世界資料夾依 `server.properties` 的 `level-name` 決定（預設 `world`），支援兩種格式：
  - Minecraft 26.x 起：所有維度都在 `world/dimensions/minecraft/{overworld,the_nether,the_end}`。部分重設會保留各維度的 `paper-world.yml`、`world_gen_settings.dat`（生成設定）與 `game_rules.dat`（遊戲規則）。
  - 舊版 Paper／Folia：`world`、`world_nether`、`world_the_end` 三個資料夾，部分重設會刪掉整個對應資料夾。
- 完整重設會一併刪除各維度的 `paper-world.yml`（回傳的 `deleted_config` 會列出），下次開機時以預設值重新產生。要長期保留的世界設定，建議寫在 `config/paper-world-defaults.yml`。
- `plugins/`、`config/`、`server.properties` 等伺服器設定都不受影響。
- 安全限制：`level-name` 必須是單純的資料夾名稱；符號連結、或看起來不是世界資料的資料夾（例如 `level-name` 被改成 `plugins`）都會略過，不會刪除。

## 主控台與 log

| 工具 | 參數 | 說明 |
|---|---|---|
| `console_command` | `name`、`command`、`via`、`colors` | 在執行中的實例執行主控台指令（不加 `/`），回傳輸出並移除顏色碼。預設（`via: "rcon"`）透過容器內的 RCON 執行，AI 不需要密碼。`stop`、`restart`（Velocity 為 `shutdown`、`end`、`stop`）會被拒絕，請改用對應的工具。Velocity 本身沒有 RCON，要用 RCON 需要 Velocircon 插件（預設安裝）。RCON 只帶回指令執行當下印出的內容，稍後才送出的回覆（例如 `lp editor`／`lpv editor` 的網址）會遺失。`via: "stdin"` 改把指令寫進伺服器的主控台輸入並立即回傳；下指令的是主控台，所以所有輸出（包含稍後的回覆）都寫進 log，用 `logs_tail` 讀取，沒有 Velocircon 的代理也能用。每次只能一行，換行和其他控制字元會被拒絕。`colors: true` 會保留 RCON 回覆中的 `§` 顏色碼（桌面 GUI 使用）。 |
| `logs_tail` | `name`、`lines`、`level`、`plugin`、`contains`、`colors`（`name` 以外都選填） | 讀取 `logs/latest.log` 最近的紀錄。`lines` 預設 100、最多 1000，堆疊追蹤算一筆。`level` 可為 `all`、`info`、`warn`、`error`（最低等級）。`plugin` 篩選特定插件的紀錄，`contains` 篩選包含某段文字的紀錄（不分大小寫）。`colors: true`（桌面 GUI 使用）：實例執行中時，改從即時主控台輸出（最近 1000 行）讀取並保留 ANSI 顏色，第一行為 `# console: …` 而不是 `# logs/latest.log: …`；其他情況照常讀檔。`latest.log` 本身沒有顏色。 |

## 插件

| 工具 | 參數 | 說明 |
|---|---|---|
| `plugin_list` | `name` | 列出已安裝的插件，以及每個插件保存的舊版備份。 |
| `plugin_deploy` 🔒 | `name`、`upload_id`、`restart`（選填，預設 false） | 把上傳的插件放進 `plugins/`。若已安裝同名插件（依插件名稱判斷，見下方），舊的 jar 會移到備份。`restart=true` 時會重啟執行中的實例，並回報插件是否成功載入。 |
| `plugin_remove` 🔒 | `name`、`plugin` | 從 `plugins/` 移除插件，jar 會保留為備份，設定資料夾不動。重啟後才會卸載。 |
| `plugin_rollback` 🔒 | `name`、`plugin`、`restart`（選填） | 換回最近一次的備份版本，目前的版本則變成備份，所以退回兩次等於換回來。 |

`plugin` 參數是 `plugin.yml` 中的插件名稱（例如 `LuckPerms`），不是檔名；Velocity 插件則是 `velocity-plugin.json` 的 `id`（例如 `luckperms`、`velocircon`）。同時支援兩種平台的 jar（例如 ViaVersion）在代理上以 `id` 稱呼（`viaversion`），在 Paper／Folia 上以 `plugin.yml` 的名稱稱呼（`ViaVersion`）。Paper 插件只能部署到 Paper／Folia，Velocity 插件只能部署到代理，放錯會被拒絕。

## server.properties

只適用於 Paper／Folia，Velocity 代理會回錯誤。

| 工具 | 參數 | 說明 |
|---|---|---|
| `properties_get` | `name` | 列出 AI 可以修改的參數：目前的值、型別或允許值、何時生效、說明。也會列出服務管理的參數（不可修改）與檔案中的其他參數。敏感值會遮蔽。 |
| `properties_set` 🔒 | `name`、`values`、`restart`（選填，預設 false） | 一次修改多個參數，例如 `{"difficulty": "hard", "view-distance": 12}`。先驗證所有值（型別、範圍、允許值），只要有一個不合法就**完全不寫入**，並列出所有錯誤。寫入前備份舊檔。實例執行中且 `restart=true` 時會重啟讓設定生效。 |

可修改的參數（共 54 個，完整清單與說明以 `properties_get` 為準）：

- **遊戲**：`motd`、`difficulty`、`gamemode`、`force-gamemode`、`hardcore`、`pvp`、`allow-flight`、`allow-nether`、`spawn-animals`／`spawn-monsters`／`spawn-npcs`、`spawn-protection`、`enable-command-block`、`max-players`、`player-idle-timeout`、`op-permission-level`、`function-permission-level`
- **連線與存取**：`online-mode`、`white-list`、`enforce-whitelist`、`enforce-secure-profile`、`prevent-proxy-connections`、`accepts-transfers`、`hide-online-players`、`enable-status`、`log-ips`、`broadcast-console-to-ops`、`broadcast-rcon-to-ops`、`rate-limit`
- **效能**：`view-distance`、`simulation-distance`、`entity-broadcast-range-percentage`、`max-tick-time`、`network-compression-threshold`、`max-chained-neighbor-updates`、`sync-chunk-writes`、`region-file-compression`、`use-native-transport`、`pause-when-empty-seconds`、`max-world-size`
- **世界生成**：`level-name`、`level-seed`、`level-type`、`generator-settings`、`generate-structures`、`initial-enabled-packs`、`initial-disabled-packs`
- **資源包**：`resource-pack`、`resource-pack-sha1`、`resource-pack-id`、`resource-pack-prompt`、`require-resource-pack`
- **其他**：`text-filtering-config`、`bug-report-link`

部分參數在新版已移除，寫入後伺服器會忽略（說明中有註明）：`spawn-animals`、`spawn-npcs` 於 1.21.2 移除；`pvp`、`allow-nether`、`spawn-monsters`、`enable-command-block` 於 1.21.9 改為遊戲規則（`pvp`、`allowEnteringNetherUsingPortals`、`spawnMonsters`、`enableCommandBlocks`），請用主控台的 `/gamerule` 修改。

生效時機（回傳的 `effect`）：

- `restart`：下次開機生效。
- `new_world`：只在產生新世界時使用，要停機後 `world_reset` 才會套用。包括 `level-seed`、`level-type`、`generator-settings`、`generate-structures`、`hardcore`、`initial-*-packs`，以及 `difficulty`（Minecraft 26.x 把難度存在世界裡；既有世界請用主控台的 `/difficulty` 指令）。

不能修改的參數：

- 服務管理：`server-port`、`server-ip`、`enable-rcon`、`rcon.port`、`rcon.password`。
- 強制關閉：`enable-query`、`management-server-enabled`。它們會在容器內多開網路埠，不同實例之間會互相衝突，而且 Docker 也沒有對外發佈。每次開機都會設回 `false`，`file_write`／`file_edit` 也不能修改。

不在清單中的參數（`properties_get` 的 `other`）不做驗證，必要時可以用 `file_edit` 修改。

## 設定檔

| 工具 | 參數 | 說明 |
|---|---|---|
| `file_list` | `name`、`path`、`depth`（後兩者選填） | 列出實例資料夾內的檔案。`depth` 為 1–5，預設 2。世界、log、快取資料夾不會展開；最多列 500 項。 |
| `file_read` | `name`、`path` | 讀取文字設定檔，例如 `server.properties`、Paper 設定、`plugins/*/config.yml`。上限 512 KB。鍵名看起來像秘密的值（password、secret、token、以 `key` 結尾的名稱如 `api-key`、`license-key`，`account-id`、`webhook` 等）會顯示為 `__ABMPT_REDACTED__`。只依鍵名判斷，不保證完整：不要把正式環境的金鑰放在測試伺服器上。桌面 GUI（以管理金鑰經 SSH 連線）看到的是真實值，見[遮蔽與 GUI](#遮蔽與-gui)。 |
| `file_write` 🔒 | `name`、`path`、`content` | 覆寫整個設定檔，舊版會自動備份。上限 1 MB。 |
| `file_edit` 🔒 | `name`、`path`、`old_string`、`new_string` | 把檔案中一段文字換成新內容，`old_string` 必須剛好出現一次。小幅修改時比 `file_write` 安全。 |
| `file_delete` 🔒 | `name`、`path`、`confirm` | 刪除插件資料夾內的檔案或資料夾（`plugins/<插件>/…`，或 `plugins/<插件>` 本身），例如舊的 `plugins/Matrix/motd/old`。刪除前會先複製到 `backups/<實例>/files/<時間>/`；超過 256 MB 的資料夾會被拒絕。`plugins/` 以外的東西都不能刪，`plugins/` 底下直接放的 jar 請用 `plugin_remove`，本身是或經過符號連結的路徑也會被拒絕。必須帶 `confirm=true`。 |
| `file_download` | `name`、`paths` | 把檔案或資料夾準備成可下載的檔案，回傳 `download_id` 與下載指令，見[下載檔案](#下載檔案file_download--get-downloadid)。 |

規則：

- `path` 是相對於實例資料夾的路徑，不能包含 `..`，也不能透過符號連結跑到資料夾外。
- 只能寫入文字設定檔：`yml`、`yaml`、`json`、`json5`、`properties`、`toml`、`conf`、`hocon`、`cfg`、`ini`、`txt`、`xml`、`lang`、`csv`。jar 請用插件工具。
- **下載的範圍**：`file_download` 的每個路徑都經過同樣的檢查，絕對路徑（如 `/etc/passwd`、`/home/user/.ssh`）、`..`、指向資料夾外的符號連結都會被拒絕。打包資料夾時不跟隨任何符號連結，遇到的會列在 `skipped`。`""` 代表整個實例資料夾。服務自己的資料（token、RCON 密碼所在的 `meta/`、憑證）不在實例資料夾內，無法下載。
- **下載的遮蔽**：文字檔（副檔名 `properties`、`yml`、`json`、`log`、`txt` 等）會和 `file_read` 一樣遮蔽密碼類的值，數量見 `masked_values`；超過 32 MB 的文字檔無法遮蔽，會直接拒絕而不是原樣送出。世界、jar 等二進位檔原樣打包。總量上限 2 GB（壓縮前）、5 萬個檔案、100 個路徑。
- **執行中的實例**：可以下載，但世界檔可能寫到一半。需要一致的世界時先執行 `save-all flush` 或關機。
- **遮蔽與 GUI**：設定檔的值只對 AI（以 token 經 HTTPS 連線）遮蔽。桌面 GUI 的 SSH 通道上，`file_read`、`file_edit`、`file_download`、`properties_get` 顯示真實值，因為這些秘密本來就屬於 GUI 的使用者。ABMPT 自己的秘密（RCON 密碼、AI token）在兩個通道都會清除。未遮蔽的下載只能經 SSH 取得，`GET /download/<id>` 會當作不存在。
- **遮蔽的值**：寫入時，仍含 `__ABMPT_REDACTED__` 且與讀出時完全相同的行，會保留原本的值；要設定新密碼，直接寫入真實的值。`file_read` 在有遮蔽值的檔案最上面加的 `# [abmpt] …` 說明行，原樣寫回時會自動去掉，不會寫進檔案。
- **受管理的設定**：`server.properties` 中的 `server-port`、`server-ip`、`enable-rcon`、`rcon.port`、`rcon.password`、`enable-query`、`management-server-enabled` 由服務管理，無法修改。修改 `server.properties` 建議改用 `properties_set`，會先驗證。
- 伺服器執行中修改的設定，通常要重啟（或插件自己的 reload 指令）才會生效。

## token 管理（只限桌面 GUI）

這三個工具只出現在桌面 GUI 的 SSH 連線上（以管理金鑰登入）。AI 透過 HTTPS 連線時，工具清單裡沒有它們，所以 AI 不能自己建立或撤銷 token。

| 工具 | 參數 | 說明 |
|---|---|---|
| `token_list` | — | 列出 token 名稱與建立時間，不含 token 本身。 |
| `token_create` | `name` | 建立 token，回傳 `token` 與可以直接貼上的 `mcp_entry`（和 setup.sh 印出的相同）。token 明文只出現在這次回覆，伺服器只存雜湊；稽核紀錄只寫「created token '名稱'」。名稱規則同實例名稱（1–32 個 `a-z`、`0-9`、`_`、`-`）。 |
| `token_revoke` | `name` | 撤銷 token，立即生效。 |
