# file_delete 與一次性上傳網址

2026-12-18。Matrix session 回報兩個問題：
- 用 `file_write` 建的測試 YAML 測完沒辦法刪。
- 上傳 jar 時，要自己寫腳本從 `.mcp.json` 取出 token 組 header，容易出錯，而且 AI 會碰到 token。

## file_delete

我原本提議只能刪單一檔案。使用者：「2能不能允許刪插件的資料夾 例如老版本用plugins/matrix/motd/old old不需要了但沒刪除」。

- 範圍：只能刪 `plugins/<插件>/…` 內的檔案或資料夾，以及 `plugins/<插件>` 本身。理由：插件資料夾是 AI 自己測試會產生東西的地方；world、伺服器設定、log 不該用這個工具刪（world 有 `world_reset`）。
- `plugins/` 底下直接放的檔案（插件 jar）要用 `plugin_remove`，它會保留可退回的備份。
- 符號連結：`fsguard::resolve` 會把路徑正規化，指向實例內部（例如 world）的連結也會通過檢查。所以 `check_deletable` 會比對「正規化後的路徑」與「逐段組出的原始路徑」；只要有任何一段是連結就拒絕。資料夾內的連結：備份時略過；`remove_dir_all` 只會刪連結本身。
- 刪除前一律備份到 `backups/<實例>/files/<時間>/<路徑>`，和 `file_write` 用同一個位置。資料夾超過 256 MB 就拒絕，不讓備份撐爆磁碟。
- 需要 `confirm=true`，並取得實例鎖（`run_locked`），寫入稽核。實例執行中也可以刪；結果會提醒插件可能重新建立檔案。

## upload_url

使用者同意新增。這是新的驗證方式，取捨如下：
- 網址就是短效憑證，會出現在對話紀錄裡。它只能上傳一個指定檔名的 jar，5 分鐘內有效，只能用一次；不能呼叫工具，也不能下載。外洩的影響遠小於 token。
- ticket 是 256 位元亂數，記憶體中只保存它的 SHA-256，服務重啟就全部失效。同時最多 64 個未使用的 ticket，避免被大量申請。
- 路由 `PUT /upload/once/{ticket}` 放在 token 中介層之後，不需 token，其餘檢查與 `PUT /upload` 共用 `upload::receive`。
- 稽核：`upload_url` 只記檔名、不記網址；上傳成功時，身分是申請網址的 AI；無效的網址記為 `anonymous`，不記 ticket。服務沒有記錄請求路徑的 log。
- 網址的主機：如果請求的 Host 是 `ABMPT_TLS_SANS` 中的名稱，就沿用它；否則用第一個非本機名稱，和 token_create 的 MCP 設定相同。
- 服務說明（`upload_help`）改成優先建議 `upload_url`。

## 驗證

- 單元測試：`deletable_only_inside_plugin_folders`、`delete_refuses_symlinks`（unix）、`copy_and_size_of_a_tree`。`cargo test` 64 項通過，clippy 無警告。
- 本機實測：Windows 直接執行服務，純 HTTP、127.0.0.1，暫存資料夾裡放一個假實例，用 curl 走 MCP。
  - `file_delete`：
    - 沒帶 confirm 被拒。
    - `plugins/matrix/motd/old`（資料夾）與 `plugins/matrix/motd/event.yml` 已刪除，且都在 backups 找得到。
    - `plugins/Matrix.jar`、`world`、`server.properties`、`plugins/../world` 都被拒。
  - `upload_url`：
    - 不合法檔名被拒。
    - 網址第一次上傳成功，回傳 upload_id 與插件資訊；第二次 404，亂填的 ticket 也是 404。
    - 不帶 token 的 `/upload` 回 401。
    - 稽核裡找不到 ticket。
  - 測試服務事後已停止。
