# 終端機介面（TUI）

> **已移除（2026-12-08，`feat/gui-ssh`，已合併 main）**：使用者要求刪除容器內的 TUI，管理介面改為透過 SSH 連線的桌面 GUI。`abmpt tui`、ratatui、`data/admin.sock` 與身分 `human:tui` 都已不存在，見 `gui-ssh.md`。TUI 有而 GUI 原本沒有的插件移除／退回、重置世界、刪除實例，之後都已在 GUI 補上（同樣要輸入實例名稱確認）。以下為當時的紀錄。

日期：2026-11-27。使用者問「TUI 能不能有個人用的介面去管理實例」，同意提案「照這個做」。

## 決定
- 子指令 `abmpt tui`，以 `docker exec -it abmpt abmpt tui` 執行；ratatui 0.30（crossterm），編進同一個執行檔。
- **不直接操作 Manager**：實例鎖、子程序、開機排隊都在 `serve` 行程的記憶體中，另一個行程直接動會與 AI 衝突。TUI 改走 MCP，和 AI 用同一組工具。
- **連線**：服務在 `data/admin.sock`（0600，data 為 700）開 Unix socket，掛獨立的 StreamableHttpService（allowed host 只有 localhost）。不需要 token：能 docker exec 進容器即代表已有主機權限。原本考慮的「本機 token 檔」做法因此不需要。
- 用 rmcp 內建的 `transport-streamable-http-client-unix-socket`，當時是為了避免引入 reqwest（其預設 TLS 為 aws-lc-rs，建置較重）。之後預設插件功能仍加入了 reqwest 0.12，但只開 rustls、不帶 provider，沒有引入 aws-lc（見 `default-plugins.md`）。
- 身分 `human:tui`（含冒號，不會與 token 名稱衝突）。
- 稽核：實測兩分鐘輪詢就產生 93 筆唯讀紀錄，因此 TUI 的唯讀輪詢（instance_list、instance_get、logs_tail、plugin_list）不寫入稽核紀錄，其餘操作照常記錄。2026-12-07 起清單改名 `POLL_UNAUDITED`，加入 `instance_stats`，也套用到桌面 GUI（見 `gui.md`）。
- 第一版範圍：列表、開關機、重啟、初始化、log（等級篩選）、主控台、插件移除與退回、重設世界（只做完整重設）、刪除。不含上傳與設定檔編輯。重設世界與刪除需輸入實例名稱確認；插件移除／退回按 y 確認。

## 驗證（真實容器，tmux 模擬終端機）
畫面與中文寬度正常；插件分頁顯示版本與備份數；開機期間 AI 呼叫 instance_stop 收到「human:tui 正在 instance_start」；開機完成摘要「成功，15.6 秒」；log 分頁顯示即時 log；主控台 `list` 有輸出、`stop` 被拒絕；關機；重設世界輸入錯誤名稱被取消、正確名稱後釋放 6.3 MB；插件退回 5.5.71→5.5.53；刪除 beta；說明視窗；q 離開後終端機還原（rc=0）；稽核紀錄有 human:tui 的各項操作。服務未執行時 `abmpt tui` 顯示連線錯誤。
已知：`lp info` 經 RCON 回傳 (no output)，因 LuckPerms 非同步回覆指令來源，屬 RCON 限制。

## Velocity（2026-12-02）
列表中代理標示 `◆`，後端以 `└` 排在代理下方；左欄加寬為 47、名稱截斷為 20 字元，避免長名稱擠歪欄位。

## 介面語言（2026-11-27）
使用者要求「setup.sh和控制台都該用純英文」。TUI 所有畫面文字、訊息、說明視窗改為英文（狀態顯示 running／starting／stopping／init／new／stopped），確認視窗改為自動換行。程式中只剩 CJK 寬度換行的單元測試含中文。tmux 實測畫面、說明、確認視窗都正常顯示。
