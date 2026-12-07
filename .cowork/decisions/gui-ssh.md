# 桌面 GUI 改走 SSH、移除 TUI、setup.sh 全螢幕畫面

日期：2026-12-08，分支 `feat/gui-ssh`（未合併、未 push）。使用者附上 WHAT Plus 與 MISF 的截圖，要求：「把內部的TUI實例管理刪除 已連接顯示在 設定按鈕做在左上角 點下後開啟設定視窗 可以拉動大小 拉出 不是卡在主視窗內 做中英雙語 UI可以參考 管理UI做成SSH形式 預設不生成 setup.sh會抓主機上的ssh authorized_keys 用TUI方式可以選擇金鑰」。之後以多輪問答確定細節（使用者要求用繁體中文、問題可以超過 4 個）。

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
- 翻譯：`.slint` 用 `@tr` ＋ bundled translations（`.po`，不用 msgctxt），Rust 端用 `i18n.rs` 的表。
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
