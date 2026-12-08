# 桌面 GUI（abmpt-gui）

> **連線方式已改變（2026-12-08，`feat/gui-ssh`，已合併 main）**：GUI 改用 SSH 與管理金鑰連線，HTTPS + token、指定 CA、`X-Abmpt-Client` header 與 DPAPI 儲存 token 都已移除；新增設定視窗、無邊框主視窗與中英雙語。見 `gui-ssh.md`。以下為之前的紀錄。

日期：2026-12-07，分支 `feat/gui-man`，2026-12-08 依使用者指示 fast-forward 合併 main（沒有 push）。使用者先要求可行性評估，比較原生程式（egui）、服務內建網頁、沿用 TUI 三案後，指示「做看看 1+2 階段」：第 1 階段為狀態儀表板，第 2 階段為 CPU／記憶體／TPS 工具與趨勢圖。指定使用 Slint（訊息寫成「silent」，確認後為 Slint），token 使用完整權限，重點是能在 GUI 直接輸入主控台指令。

## 決定
- **框架**：Slint 1.19。授權為 GPLv3，可與本專案的 AGPLv3 一起使用。
- **獨立 Cargo 專案** `gui/`，有自己的 `Cargo.lock` 和空的 `[workspace]`。Dockerfile 只複製 `src/`，服務映像不會編譯 Slint。
- **連線**：與 AI 相同，使用 HTTPS `/mcp` 加 token（rmcp reqwest client；reqwest 0.13 由 rmcp 3.11 決定）。
  - TLS 用 rustls + ring，和服務一致；不用 aws-lc，Windows 上不需要 cmake／NASM。
  - 有指定 CA 檔時用 `tls_certs_only`，只信任 `ca.crt`；留空才用系統憑證存放區。
- **權限**：不做唯讀 token（使用者選擇全權）。開關機、重啟、主控台指令照常寫入稽核，身分是 token 名稱。重啟與關機前跳出確認視窗。
- **稽核**（使用者同意「GUI 輪詢不記錄」）：
  - GUI 的每個請求都帶 `X-Abmpt-Client: gui`。
  - `mcp::is_polling_client` 判斷呼叫來自 TUI 或 GUI，`POLL_UNAUDITED`（原 `TUI_UNAUDITED`，另加入 `instance_stats`）列出的唯讀工具不寫入稽核。
  - 已知的取捨：任何用戶端都能帶這個 header，隱藏自己的唯讀查詢；會改變狀態的操作不受影響。此取捨在詢問使用者時已說明。
- **instance_stats**（`src/instance/stats.rs`）：
  - 從 `/proc/<pid>/stat` 讀 utime+stime 和執行緒數，從 `/proc/<pid>/status` 讀 VmRSS。
  - CPU% 以前一次讀取為基準，存在 `ProcHandle::cpu_prev`；開機後第一次讀取是開機以來的平均。
  - 主機資訊讀 `/proc/loadavg` 和 `/proc/meminfo`。容器內讀到的是主機的值。
- **TPS**：
  - Paper 的 `tps` 輸出為 1／5／15 分鐘平均，放在 `tps`。
  - Folia 的輸出是「Server Health Report」，只有各區域的 Lowest／Median／Highest Region TPS（實測得知），放在另一個欄位 `region_tps`，避免同一個欄位兩種意思。
  - GUI 的目前值：Paper 取 1 分鐘平均，Folia 取中位數。

- **舊版服務**：沒有 `instance_stats` 時 GUI 仍可使用，只是數值與圖表空白（`refresh` 忽略 stats 失敗）。
- **本機建置輸出**（2026-12-08，使用者要求降低 C 槽寫入）：以專案根目錄與 `gui/` 的 `.cargo/config.toml` 設定 `target-dir`，使用者電腦上原為 `G:/code/ABMPT` 與 `G:/code/abmpt-gui`；2026-12-08 使用者要求 GUI 也放 `G:\code\ABMPT`，`gui/.cargo/config.toml` 改為同一個目錄（同時建置時一邊會等鎖）。`.cargo/` 列入 `.gitignore`（使用者選擇 .gitignore 而非 `.git/info/exclude`），屬個人設定不進 Git。

## 實測發現與修正
- **RCON 洗版**：Paper 每次 RCON 連線會在 log 寫「Thread RCON Client … started」與「… shutting down」兩行。服務讀玩家數（`list`）時就會連線，TUI 原本每 2 秒觸發一次，GUI 再加上 `tps`，log 幾乎被這些行佔滿。修正如下：
  - 服務端 `Manager::status_rcon` 把 `list`、`glist`、`tps` 的結果依（實例、指令）保留 10 秒。
  - GUI 預設隱藏這兩種行，有勾選框可以關閉。
- **Slint Path**：預設保持長寬比，圖表線條只畫在中間一小塊。改用 `fit: fill`。
- **log 自動捲動**：`serial` 改變時 ListView 的高度還沒更新，捲不到底。改為在 `content-height`／`visible-height` 改變時也捲到底。
- **確認視窗**：按鈕被拉高。改在按鈕前加入會伸展的空白。
- **錯誤訊息**：rmcp 的原始錯誤很長，`client::explain` 改成白話說明 token 被拒、憑證不受信任、連線被拒、找不到主機、逾時。
- **bash heredoc 與反斜線**：在 Git Bash 中把含 `\\` 的 Python 補丁寫在 heredoc 裡，反斜線會被吃掉，`%APPDATA%\a` 甚至變成 BEL 字元。含反斜線的補丁改用 Write 工具寫成 .py 檔再執行。

## 驗證（本機 Docker，`abmpt:gui-test` 映像，TLS 開啟）
- 實例：Velocity 代理加 Folia 後端（lobby），以及獨立的 Folia（solo）。Velocity 預設插件四個都從 Modrinth 安裝成功。
- **連線**：以 PrintWindow 截圖，用 SetCursorPos／SendKeys 操作。
  - 指定 `ca.crt` 經 HTTPS 連線成功。
  - 不指定 CA 時顯示「憑證不受信任」。
  - token 錯誤時顯示「token 被拒」。
  - 埠錯誤時顯示「連線被拒」。
- **列表**：代理與後端排列正確。CPU、記憶體、Folia TPS 20.0 正常顯示。
- **主控台**：`list` 有輸出；`stop` 被拒絕並以紅字顯示。
- **狀態分頁**：四張圖、資訊欄、Folia 區域 TPS 正常；代理的 TPS 圖為空白。
- **插件分頁**：顯示 luckperms、velocircon、viabackwards、viaversion 及其版本。
- **重啟代理**：按鈕先顯示確認視窗；重啟期間列表顯示 busy；完成後狀態列顯示「Restarted 'proxy': booted in 2.3 s」。
- **稽核紀錄**：GUI 開著好幾分鐘，沒有任何輪詢紀錄。`console_command`、`instance_restart` 有紀錄（gui-test）。沒有帶 header 的 curl 呼叫 `instance_stats` 有紀錄。
- **測試數**：服務端 `cargo test` 44 項、GUI 6 項全部通過，兩邊 clippy 都沒有警告。
- **建置**：release 版為單一 exe，約 24 MB。
- **未驗證**：
  - Paper（本機沒有 Paper jar）的 `tps` 解析只有單元測試。
  - 沒有在 .206 上實測。
  - 沒有在 Linux／macOS 上建置 GUI。

## 列表改成樹狀（2026-12-08）
使用者看到列表中 `└` 顯示成 `L`，要求排版更直觀（代理為一組，後端縮排在下）。改為：後端縮排 22px，由代理的燈號畫樹狀線連到各後端（最後一個後端線收在中間）；代理名稱粗體，狀態列前加紫色 `PROXY` 標籤；每組（頂層實例）之間加分隔線；不再使用 `◆`／`└` 字元，避開字型問題。名稱欄 150→160px，列表 380→390px。GUI 測試 6 項、clippy 通過；使用者關閉 GUI 後重建 release。

## 偏好設定位置、token 儲存、Skia 與素材（2026-12-08）
使用者指定「偏好設定儲存在 .config/abmpt-gui」，可參考 MISF-Management-Terminal 與 What-Have-I-Actually-Transacted-Plus，「認為適合的視窗也可以搬過來」；途中補充「TOKEN 也該儲存 不用每次輸入」、「assets 也放了 icon 和字體檔案 另外渲染用 SKIA 引擎」。
- 位置：`{USERPROFILE|HOME}/.config/abmpt-gui/config.json`，`ABMPT_GUI_CONFIG` 可覆寫。舊的 `%APPDATA%\abmpt-gui\config.json` 在啟動時搬移後刪除，避免 token 留兩份。
- 從參考專案採用：暫存檔加改名的原子寫入、損毀檔改名 `.corrupt`（WHATPlus）；記住視窗大小與最大化、外觀（系統／淺色／深色，`Palette.color-scheme`）、Skia renderer、Fluent 樣式、內嵌 Noto Sans TC、winresource 內嵌 ico（MISF）。視窗大小改在 close_requested 時讀取，不依賴 winit 事件。未搬：MISF 的多頁設定視窗、字型與語言選項等；ABMPT GUI 的項目少，一個 Preferences 對話框就夠。
- token：欄位由 `remember_token`（預設關）改為 `save_token`（預設開），舊檔的 false 不沿用。Windows 以 DPAPI（`CryptProtectData`，CRYPTPROTECT_UI_FORBIDDEN）加密，以 hex 存在 `token_protected`，`token` 欄位留空；解不開時提示重新輸入。非 Windows 維持明文加 0600。`ABMPT_TOKEN` 提供的 token 不寫入。新增依賴 `windows-sys 0.61`（只在 Windows target）。儲存是使用者明確要求的；加密比原本的明文選項安全，所以沒有另外詢問。
- 素材：使用者放入 `assets/ABMPT-MCP.png`（512 px）與 `Noto_Sans_TC.zip`（75 MB）。用 PowerShell System.Drawing 產生 `assets/icons/abmpt.ico`（16–256 px，PNG 壓縮項目）與 `abmpt-256.png`；從 zip 只取出可變字重檔與 OFL.txt 放進 `assets/fonts/`。zip 本身加入 .gitignore，不進版本控制。
- 驗證：GUI 單元測試 11 項（含真實 DPAPI 往返、檔案中不含 token 明文、損毀檔、搬移、舊檔預設值），clippy 與 RustRover 檢查沒有問題，release 建置成功（約 45 MB，skia-safe 0.157）。未實際開啟視窗確認 Preferences 對話框、外觀切換、字型、圖示、視窗大小還原與舊檔搬移：自動模式禁止在測試中結束 GUI 行程。
