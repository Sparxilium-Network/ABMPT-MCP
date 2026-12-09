# 桌面 GUI 改走 SSH、移除 TUI、setup.sh 全螢幕畫面，以及之後的 GUI 管理功能

日期：2026-12-08，在 `feat/gui-ssh` 分支開發，同日依使用者指示快轉合併 main（沒有 push）。

內容：使用者的決定 → 服務端 → setup.sh → GUI → 實測與驗證；之後兩段追加功能各自有決定、做法、實測與驗證：
- 插件與設定檔管理（上傳／移除／退回插件、編輯設定檔，`abmpt-upload` 子系統）。
- 實例管理、核心 jar、下載、server.properties 表單（`abmpt-download` 子系統）。

緣起：使用者附上 WHAT Plus 與 MISF 的截圖，要求：「把內部的TUI實例管理刪除 已連接顯示在 設定按鈕做在左上角 點下後開啟設定視窗 可以拉動大小 拉出 不是卡在主視窗內 做中英雙語 UI可以參考 管理UI做成SSH形式 預設不生成 setup.sh會抓主機上的ssh authorized_keys 用TUI方式可以選擇金鑰」。之後以多輪問答確定細節（使用者要求用繁體中文、問題可以超過 4 個）。

## 使用者的決定（依問答編號）
- 1A／13：管理介面就是現有的 GUI，改用 SSH 連線。2A：GUI 只用 SSH，拿掉 token 登入與 DPAPI。
- 3：setup.sh 最後詢問是否啟用；不啟用就完全不開 port。7：SSH port 綁 `ABMPT_BIND_IP`（使用者選「綁」）。
- 4A／10／19A／20：setup.sh 讀主機上所有可登入使用者（加 root）的 authorized_keys；整個 setup.sh 改成方向鍵、空白鍵、Enter 的 console UI（whiptail，沒有時退回文字）。
- 5：金鑰只收 Ed25519 與 P-256 以外的 ECDSA，並強制 ML-KEM。24：演算法照建議清單。23：不做 IP 白名單。
- 6：稽核身分照提案 `ssh:<金鑰註解>`。8：主機金鑰照 WHAT Plus 的 TOFU。
- 9A：TUI 全部刪除（`abmpt tui`、ratatui、admin.sock）。
- 11：主視窗不顯示已連線狀態，只在設定頁看得到。12／21：主版面不變，設定按鈕做在左上角與視窗按鈕同一列（因此主視窗改無邊框自訂標題列）。
- 14／15：設定是獨立、可調整大小的視窗；連線頁含位址、port、指紋、金鑰選擇（掃 `.ssh`）、瀏覽私鑰、密語、連線／中斷；偏好設定含外觀、字型（Noto／Noto 粗體／系統）、語言；另有關於頁。
- 16／17：中英雙語，預設跟隨系統、存在偏好設定；只翻譯 GUI，其他（服務、setup.sh）維持英文。
- 22：管理金鑰只能在 setup.sh 管理；GUI 只能列出、新增、撤銷 token。使用者追問「GUI 管理 token 會被 AI 拿來自己 token 為何會跟 SSH 有關聯」：說明兩個通道的工具組分開，token 工具只掛在 SSH 通道上，AI 的 HTTPS 通道看不到。
- 25：在分支上做。之後要求 GUI 的 Cargo 輸出也放 `G:\code\ABMPT`，不要另開 `G:\code\abmpt-gui`。

## 服務端（fb84729）
- russh 0.65，`default-features = false, features = ["ring"]`（不用 aws-lc，Windows 不需 cmake／NASM）。
- 演算法：kex 只有 `mlkem768x25519-sha256`（加 ext-info、strict-kex 擴充）；cipher `chacha20-poly1305`、`aes256-gcm`；MAC 清單 hmac-sha2-512／256-etm（AEAD 下用不到）；主機金鑰 Ed25519；不壓縮；只收公鑰；3 次嘗試；最多 8 條連線；閒置 15 分鐘斷線、keepalive 60 秒；認證失敗延遲 1 秒。
- `data/ssh/admin_keys` 每次登入都重讀；忽略選項欄（如 `from=`）與不支援的型別；身分取註解（去控制字元、最多 64 字），沒有註解用指紋前段。沒有任何金鑰時 SSH 不啟動，只寫警告。
- 主機金鑰 `data/ssh/host_ed25519` 第一次產生，以 `util::write_private`（600）寫入；`ssh/` 加入 `private_dirs`。
- 每條連線一個 channel，只接受 `abmpt-mcp` 子系統；shell／exec／pty 拒絕，`tcpip_forward` 回 false。
- MCP：rmcp `transport-async-rw`。`SshMcp` 在 extensions 放入帶 `Agent` 的 `http::request::Parts`，既有工具不必改。HTTPS 與 SSH 各有工具組：`AbmptMcp::new` 與 `new_admin`（多 `admin_tool_router` 的 `token_list`／`token_create`／`token_revoke`）。
- 稽核：`is_polling_client` 改成身分以 `ssh:` 開頭；`X-Abmpt-Client` header 與 `human:tui` 一併移除。token 名稱規則不允許 `:`，HTTPS 身分不會被誤判。`token_create` 自己寫稽核，只記名稱。
- 設定：`ABMPT_SSH`（預設 off）、`ABMPT_SSH_LISTEN`（容器內，預設 `0.0.0.0:3308`）。
- 實測問題：`#[tool_handler]` 預設呼叫 `Self::tool_router()`，SSH 上看不到 token 工具；改成 `#[tool_handler(router = self.tool_router)]`。拿掉 `mod tui` 時殘留的 `#[cfg(unix)]` 落到 `mod util` 上，造成大量編譯錯誤。測試中 reqwest 需要先安裝 rustls provider。

## setup.sh（3451553）
- 全部提問改成 whiptail 畫面（`ask_yes`、`ask_text`、`choose`、`checklist`、`show` 包裝；`3>&1 1>&2 2>&3`）。沒有 whiptail、不是終端機、`upgrade` 模式，或 `ABMPT_SETUP_PLAIN=1` 時用文字提問。
- 步驟改為 6 步，第 5 步「Desktop GUI (SSH)」：預設否；port 不能是 3307 或 65000–65100；金鑰清單來自現有 `admin_keys`（預設勾選）與 root、可登入使用者的 `authorized_keys`／`authorized_keys2`；不支援的與被忽略的選項列在說明中；可貼上公鑰；寫入 600。
- 發佈 SSH port 用疊加檔 `docker-compose.ssh.yml`，由 `.env` 的 `COMPOSE_FILE` 選擇；Windows 上 Compose 的預設分隔字元不是 `:`，所以固定 `COMPOSE_PATH_SEPARATOR=:`。`.env` 升到第 4 版：補 `ABMPT_SSH=off`、`ABMPT_SSH_PORT=3308`、`COMPOSE_PATH_SEPARATOR`、`COMPOSE_FILE`。
- `compose up` 加 `--remove-orphans`；啟用時結尾印出 `ssh-keygen -lf data/ssh/host_ed25519` 的指紋。

## GUI（3515e15）
- 用戶端：russh（ring）＋ rmcp client `transport-async-rw`，演算法與服務相同。TOFU：`check_server_key` 記下指紋；沒有已信任的指紋回 `UnknownHost`，不同回 `HostKeyChanged`，兩者都由使用者在設定視窗決定。指紋以 `host:port` 為鍵存在設定檔（IPv6 加方括號）。
- 私鑰：掃 `~/.ssh`，不解密就讀出型別、註解、指紋；加密的 OpenSSH 私鑰把註解放在加密區，改讀同名 `.pub`（公鑰相同才採用）。密語不存。
- 視窗：主視窗 `no-frame`，標題列與縮放邊緣照 WHAT Plus（`slint::winit_030` 的 `drag_window`／`drag_resize_window`、Windows 11 圓角）；設定視窗用系統外框，大小另外記住。MISF 的做法：Slint global 每個視窗各一份，`Theme` 兩邊都要設定。
- 翻譯：`.slint` 用 `@tr` ＋ bundled translations（`.po`，不用 msgctxt），Rust 端用 `i18n.rs` 的表。（2026-12-08 之後改為 MISF 式 JSON 與 key，見 `gui-i18n.md`。）
- Cargo 輸出：`gui/.cargo/config.toml` 改成 `target-dir = "G:/code/ABMPT"`，與服務共用（exe 在 `G:\code\ABMPT\release\abmpt-gui.exe`）。舊的 `G:\code\abmpt-gui` 留給使用者刪除。

## 實測發現與修正
- `select_bundled_translation` 在第一個視窗建立前呼叫會失敗（還沒有 Slint context），建立視窗時又自動選系統語言，結果設定英文仍顯示中文。改在建立視窗之後呼叫。
- 設定檔中指紋為空字串時被當成「金鑰改變」；改為空字串視同未信任。
- Fluent ComboBox 的 `current-value` 被賦值後不再跟著 `current-index`，畫面顯示的是第一把金鑰；改成雙向綁定 `key-label` 由 Rust 一起設定，並把清單外的已選檔案加入清單。
- Windows 的連線錯誤訊息是系統語言（例如「目標電腦拒絕連線 (os error 10061)」），`explain` 改以錯誤碼判斷。

## 驗證
- 服務：`cargo test` 51 項、clippy 無警告；`ssh::tests` 以 russh client 完成 ML-KEM 交握、`token_create` 回傳 `abmpt_` 與 `https://…:3307/mcp`、稽核身分 `ssh:tester@pc` 且不含 token、輪詢不記錄；傳統 kex 與未知金鑰被拒；HTTPS 工具組沒有 token 工具。
- setup.sh：Debian 替身測試 18 個情境 95 項全部通過（含 GUI 啟用、選金鑰、P-384 貼上、RSA 被拒、全部取消即關閉、第 1 版 `.env` 升級到第 4 版）；expect 驅動 whiptail 跑完整流程（金鑰寫入、`ABMPT_SSH=on`）；`docker compose config` 確認 SSH port 發佈在綁定位址。
- GUI：單元測試 15 項、clippy（含 capture feature）無警告。在 Windows 本機直接執行服務（`ABMPT_TLS=off`、`ABMPT_SSH=on`、127.0.0.1:3399），ignored 測試 `live_service` 通過：第一次連線要求信任、錯誤指紋回報改變、`instance_list`、建立／列出／撤銷 token；稽核紀錄身分為 `ssh:tester@pc`，不含 token。以 `capture` feature 截圖檢查主視窗與設定視窗各頁（中英文、淺色／深色、新 token 方塊、金鑰改變警告）。
- 本機 Docker 容器實測（2026-12-08，`ABMPT_SSH=on`、TLS 開啟）：沒有管理金鑰時 SSH port 不開並寫警告；加入金鑰重啟後載入 2 把（RSA 跳過）；`ssh-keygen -lf` 指紋與服務 log 相同；`live_service` 通過；OpenSSH 10.6 的 exec、RSA、傳統 kex、port forwarding 都被拒。建立 Velocity 代理 + Folia lobby + 獨立 Folia solo 後以 capture 截圖：中文淺色與英文深色的列表、CPU／記憶體／TPS、圖表、插件、確認視窗正常；GUI 重啟代理、關閉與啟動 solo、建立與撤銷 token 都成功；稽核身分 `ssh:gui-tester@pc`、不含 token、沒有輪詢紀錄。修正（1c5357f）：token 頁在新 token 方塊展開時清單被擠掉，改為可捲動頁面；Velocircon 的 INFO 行納入「隱藏 RCON 連線訊息」。capture 新增 `ABMPT_GUI_CAPTURE_SELECT`／`_ACTION`（restart|stop|start）／`_TOKEN`。
- 未驗證：compose 疊加檔實際啟動、.206 主機、手動操作（拖曳、縮放、最大化、瀏覽對話框、複製到剪貼簿、密語輸入）、Linux／macOS 上建置 GUI。

## 插件與設定檔管理（2026-12-08）
使用者問「有沒有辦法做到可以在這個gui內改插件設定 上傳 刪除插件」。說明服務端已有 `plugin_remove`／`plugin_rollback`／`file_*`，缺的只有上傳（`PUT /upload` 需要 token，GUI 沒有）。問答結果：
- 上傳方式：SSH 上傳子系統（另一選項是 MCP 工具帶 base64，大小受限）。
- 編輯範圍：整個實例的文字設定檔，與 AI 的 `file_read`／`file_write` 相同（另一選項是只限 `plugins/`）。
- 重啟：一律不重啟（部署、移除、退回都用 `restart=false`，使用者自己按重新啟動）。
- 分支：直接接在 `feat/gui-ssh` 上。

### 做法
- 服務：新增 `src/upload.rs`，`PUT /upload` 與 SSH 共用接收邏輯（檔名、zip、大小上限、稽核）；另加 2 分鐘無資料就中斷。`abmpt-upload` 子系統：一行 JSON 標頭 `{"filename","size"}`、剛好 size 位元組、EOF；回一行 JSON。每條連線一個 MCP channel 加最多 2 個同時上傳。
- GUI：插件分頁改用輪詢的 `plugin_list`（SSH 身分不稽核），每列有「設定檔」「退回…」「移除…」，上方「上傳插件…」（rfd 選檔）。新增「設定檔」分頁：資料夾欄位＋檔案清單（`file_list` depth 5，只留可編輯副檔名）＋ TextEdit；未儲存時切換會詢問捨棄。確認視窗改成通用（停止、重啟、移除、退回、捨棄）。

### 實測發現與修正
- `file_read` 在有遮蔽值的檔案最上面加 `# [abmpt] … __ABMPT_REDACTED__ …` 說明行；原樣寫回時這行含佔位字串卻對不到原檔的遮蔽行，`file_write` 拒絕（LuckPerms 的 config.yml 就會遇到）。**AI 讀了再原樣寫回也會失敗**，屬於既有問題。修正：服務寫入前去掉第一行的這個說明（`files::strip_read_note`，只認自己的格式）；GUI 載入時也先去掉，不顯示在編輯器。
- Git Bash heredoc 吃掉 Python 補丁中的 `\n`（再次發生），含反斜線的補丁一律用 Write 寫成 .py。

### 驗證（本機 Docker，Folia 實例 solo，TLS 與 SSH 開啟）
- 服務 `cargo test` 53 項（含 `upload_over_ssh_next_to_mcp`：MCP 開著時上傳、位元組不足、檔名不合法、超過上限、標頭錯誤、第二個 MCP 子系統被拒；`read_note_is_dropped_on_write`），clippy 無警告。GUI 測試 19 項，clippy（含 capture）無警告。
- capture（`ABMPT_GUI_CAPTURE_PLUGIN`、`_EDIT`）：上傳 ViaVersion 部署成功；再上傳一次顯示「已取代…（保留為備份）」且「退回…」變成可按；退回、移除成功並顯示確認視窗；FreedomChat 與 LuckPerms 設定檔開啟、修改（標題出現 ●）、捨棄確認、儲存成功。容器內檔案只多出新增的那行，LuckPerms 被遮蔽的值保持原值，備份在 `backups/solo/files/` 與 `backups/solo/plugins/ViaVersion/`。
- 稽核：`upload`、`plugin_deploy`、`plugin_rollback`、`plugin_remove`、`file_list`、`file_read`、`file_write` 都記為 `ssh:gui-tester@pc`；輪詢的 `plugin_list` 沒有紀錄。
- AI 端：以 HTTPS token 對 LuckPerms config.yml 做 `file_read` → 原樣 `file_write`，修正後回「unchanged」。
- 未驗證：手動操作（真的按按鈕、檔案對話框、在 TextEdit 打字）、Velocity 代理上的插件上傳、大檔（接近 512 MB）上傳。

## 實例管理、核心 jar、下載、server.properties 表單（2026-12-08）
使用者問「有深色模式嗎／重置世界 等功能有在gui內嗎」。深色模式已有（偏好設定的外觀）。其餘 GUI 缺的功能列出後，使用者全選：重置世界、建立／刪除實例、核心 jar 管理與下載檔案、server.properties 表單。重置世界的備份選擇「照現在，不備份」：與 `world_reset` 現況相同，不另做備份，保護靠確認視窗要輸入實例名稱（刪除實例也一樣）。

### 做法
- 服務：`src/ssh.rs` 新增 `abmpt-download` 子系統（一行 `{"download_id"}` → 一行標頭 `{"filename","size","sha256","kind"}` + 內容），取 `file_download` 產生的同一份暫存檔；上傳與下載合計每條連線最多 2 個（`MAX_TRANSFERS`）。稽核動作 `download`。
- GUI：列表下方「新增實例…」對話框；標題右側「重置世界…」（Paper／Folia、停止時）與「刪除…」；設定檔分頁加「下載檔案…」「下載資料夾…」；新分頁 server.properties 表單（依 `properties_get` 的型別產生欄位，只送改過的值，成功後重新讀取）；設定視窗新增「核心 jar」頁（上傳、刪除）。都不重啟實例。

### 實測發現與修正
- 資料夾下載測 `config` 失敗：實例從未啟動時沒有這個資料夾（服務回「'config' not found」，屬正常）。capture 改下載 `plugins`。
- Fluent ComboBox 警告「current-value was set to "" which is not in model」：一是未設定的列舉欄位（如 `gamemode`）值為空字串，改成把目前值補進選項；二是對話框同時綁 `current-index` 與 `current-value`，改成只綁 index，名稱用 `model[index]`。
- 儲存 server.properties 後表單仍顯示舊值（capture 沒打字才看得出來），改成儲存成功就重新讀取，保留儲存結果的訊息。
- 實例列表為空時「新增實例…」浮在中間：把空白提示移到按鈕上方。
- 核心 jar 的 `label` 取自 MANIFEST，Paperclip jar 沒有 Implementation-Title，只剩 `io.papermc.paperclip.Main`；GUI 改顯示原始檔名（服務端未改）。

### 驗證（本機 Docker，乾淨的 volume，TLS 與 SSH 開啟）
- 服務 `cargo test` 53 項（`upload_over_ssh_next_to_mcp` 加上不存在的 `download_id`），clippy 無警告。GUI 測試 22 項，clippy（含 capture）無警告；翻譯無缺漏。
- capture（`ABMPT_GUI_CAPTURE_ADMIN`、`_ADMIN_CORE`、`_CORE`、`_DOWNLOAD`）跑三輪：設定視窗上傳 Folia 26.3 並匯入；建立實例（預設插件 FreedomChat、LuckPerms）；`view-distance=99` 被拒並顯示原因、`motd`／`difficulty=hard`／`view-distance=12` 存成功且重新讀取後顯示新值；重置世界（整個、部分維度的對話框，seed 12345）；下載 `server.properties`（295 B）與 `plugins` 資料夾（zip 內兩個 jar）；刪除實例。
- 稽核：`core_jar_import`、`upload`、`instance_create`、`properties_get`、`properties_set`（失敗與成功各一）、`world_reset`、`file_download`、`download`、`instance_delete` 都記為 `ssh:gui-tester@pc`。
- 未驗證：手動操作（真的按按鈕、檔案與存檔對話框）、建立時選代理、Velocity 實例的 server.properties 分頁提示、核心 jar 刪除（只截了確認畫面）、英文介面與深色外觀下的新畫面。

## 設定改為主視窗內的頁面（2026-12-08，`feat/gui-inline-settings`）
使用者附上 WHAT Plus 標題列「分析／管理」切換與 Claude 桌面版標題列的截圖，要求：「GUI的設定頁面改內置不浮空 透過上方切換」。這推翻了最初「設定視窗可以拉動大小 拉出 不是卡在主視窗內」的決定。

### 做法
- `settings.slint`：`SettingsWindow` 拆成 `SettingsState` global（所有屬性與回呼）與 `SettingsPage` 元件。Rust 一律以 `ui.global::<SettingsState>()` 存取，不再有第二個視窗，`Theme`／`T` 也只要設定一份。
- 設定頁以 `if WindowCtl.view == 1` 蓋在主畫面上方（標題列 36px 與狀態列 26px 之間），主畫面元件不被銷毀，未儲存的編輯、選取的實例、捲動位置都保留；設定頁底部放一個 TouchArea，點擊不會穿透到下面。
- 標題列：齒輪按鈕改為「實例」「設定」兩個分頁（圖示＋文字，選取時底色為 selection 色），`WindowCtl.view` 記錄目前頁面，取代 `open-settings` 回呼。
- 連線失敗或要確認指紋時（`open_settings`），若不在設定頁就切到連線頁。
- 設定檔移除 `settings_window`（`#[serde(default)]` 且未拒絕未知欄位，舊檔可讀）。capture 的 SaveMain／SaveSettings 先切換頁面再截圖。

### 實測發現與修正
- 第一次截圖分頁被拉寬到佔滿拖曳區：Rectangle 預設可水平伸展，分頁與外層 layout 設 `horizontal-stretch: 0`。

### 驗證
- GUI `cargo test` 23 項、clippy（含 capture）無警告。capture 截圖（連到實際服務 3302）：實例頁與設定頁四頁的分頁狀態、標題列主機資訊、狀態列都正常。
- 未驗證：手動點擊切換、切換時有未儲存編輯的情況、指紋確認提示在設定頁中的顯示、英文與淺色外觀。焦點留在被蓋住的主畫面輸入框時，鍵盤輸入仍會進到該輸入框（未處理）。

## 主控台捲動彈跳與常駐捲軸（2026-12-09）
使用者回報「我滑動時會一直彈跳無法看日誌」，之後附 RustRover 捲軸截圖要求「永遠保持顯示 不要隱藏覆蓋」。

### 做法
- 彈跳（`fix/gui-log-scroll`）：push_ui 每次都以新 model 取代 log，且「跟隨日誌」在 content-height 改變時就捲到底；ListView 捲動時會重估高度，於是被拉回。改為只在 log_serial 改變時換 model、LogView 加 pinned（使用者往上捲就暫停跟隨，捲回底部恢復）。
- 捲軸（`feat/gui-side-scrollbars`）：Fluent 的 ScrollBar 疊在內容上、平常只有 2px 細線，且無法換樣式。新增 `ui/scroll_bar.slint` 的 `SideScrollBar`（12px 軌道、常駐、可拖曳滑塊、點軌道翻頁、滾輪），所有 ListView／ScrollView 改成 `vertical-scrollbar-policy: always-off` 並在右側並排這條捲軸，`value <=> content-y`。
- TextEdit（設定檔編輯器、新 token 的設定片段）沒有開放捲軸政策，仍是 Fluent 的覆蓋式捲軸。

### 驗證
- GUI 測試 23 項、clippy（含 capture）無警告；capture 截圖可見實例列表與設定頁右側的軌道。
- 未驗證：內容溢出時的滑塊拖曳、點軌道翻頁、主控台實際捲動（需要手動）。

## server.properties 說明翻譯（2026-12-09，`feat/gui-prop-translations`）
使用者：「這裡原版設定有些沒翻譯 如果涉及到版本 可能需要列出/用wiki等驗證」。

### 做法
- 說明原本直接顯示服務 `properties_get` 的英文 `description`。GUI 語系檔新增 `propdesc.<key>`（中英各 54 項），`view::prop_rows` 優先使用；切換語言時 `retranslate_props` 就地更新已顯示的表單。
- 測試 `property_descriptions_match_the_service` 讀取服務的 `src/instance/properties.rs`，確認 `propdesc.*` 與服務可設定的參數完全一致；服務新增參數時測試會失敗，提醒補翻譯。

### 版本查證（minecraft.wiki 的 Server.properties 頁，2026-12-09；後段內容為摘要，非逐字）
- 25w35a（1.21.9）：`pvp` → 遊戲規則 `pvp`；`spawn-monsters` → `spawnMonsters`；`allow-nether` → `allowEnteringNetherUsingPortals`；`enable-command-block` → `enableCommandBlocks`。
- 24w33a（1.21.2）：移除 `spawn-animals`、`spawn-npcs`（wiki 未列替代）；新增 `pause-when-empty-seconds`。
- 26.3：`white-list` 預設改為 true。
- `spawn-protection`：伺服器沒有 OP 時自動停用。
- difficulty 存在世界中：wiki 未寫，依本專案在 Folia 26.3 的實測（`server-properties-api.md`）。
- 服務端英文說明有過時之處（`allow-nether`、`enable-command-block` 未註明已移除；`spawn-*` 寫成都改為遊戲規則），本次只改 GUI，未改服務。

### 驗證
- GUI 測試 24 項、clippy（含 capture）無警告。未截圖（capture 選取實例會對伺服器送 `list`），需手動看表單。

## 「已建立」狀態不消失、建立後顯示遊戲埠 0（2026-12-09，`fix/instance-created-status`）
使用者附截圖問「為何有一堆已建立一直存在」。

### 原因與修正
- 服務只在 `instance_initialize` 把 `initialized` 設為 true；一般 `instance_start` 不會，所以開過機再停止的實例，停止後 `idle_status` 仍回 `created`（文件定義為「剛建立，未開過機」）。改為 `boot_locked` 開機成功就標記（`mark_initialized`，寫入 meta）。已存在的實例：載入時若實例資料夾已有 `logs/`（伺服器開機才會產生）就補標記。
- GUI 建立成功訊息讀 `v["instance"]["game_port"]`，但 `CreateReport` 以 `#[serde(flatten)]` 攤平，欄位在最上層，所以一直顯示 0。改讀 `v["game_port"]`。

### 驗證
- 服務測試 53 項、GUI 測試 24 項、clippy 無警告。沒有自動測試涵蓋開機流程；實際狀態變化需在主機升級後確認。
