# file_download：從實例下載檔案

> 最後修改：2026-11-28 ｜ 基於 commit：`ed95df9`

使用者要求：AI 能透過 MCP 要求從主機下載實例上的文件，不能越權（例如不能下載 /home/user/.ssh 這種非實例目錄）；文件超過一個時改為壓縮包；下載暫存 24 小時。

## 決定
- 兩段式，和上傳對稱：MCP 工具 `file_download {name, paths}` 準備檔案並回傳 `download_id` 與 curl 指令；實際內容走 `GET /download/{id}`，需同一組 Bearer token（同一個中介層）。MCP 工具參數不適合承載大型二進位內容。
- 越權防護：
  - 每個路徑都用既有的 `fsguard::resolve`（拒絕絕對路徑、`..`、canonicalize 後不在實例資料夾內者，包括符號連結逃逸）。
  - 資料夾走訪用 `symlink_metadata`，完全不跟隨符號連結（不論指向內外），列在 `skipped`；FIFO／socket 等非一般檔案也略過。
  - `download_id` 只接受 32 位十六進位，避免 `/download/../..` 之類的路徑。
- 單一路徑且是一般檔案 → 原樣；多個路徑或含資料夾 → zip（Deflate，路徑相對實例資料夾，`<實例>-<UTC 時間>.zip`）。
- 機密：文字檔（副檔名清單）比照 `file_read` 用 `mask::mask` 遮蔽並經 redactor；超過 32 MB 的文字檔拒絕而非原樣送出。二進位（世界、jar、.log.gz）原樣。這是自行決定，理由是維持「AI 碰不到 RCON 密碼與設定中的密碼」的既有原則。
- 二進位檔串流寫入，不整個讀進記憶體；工具內用 `block_in_place` 避免卡住 async worker。
- 上限：壓縮前 2 GB、5 萬檔、100 個路徑。
- 不上實例鎖（唯讀）。執行中的實例會在 note 提醒 `save-all flush`。
- 暫存 `data/downloads/<id>.bin` + `<id>.json`；啟動時與每小時清除超過 24 小時者，期間可重複下載。GET 會寫稽核（action `download`）。

## 實測（Folia 26.3，真實容器，執行中的實例）
- 拒絕：`../../meta/a.json`、`/etc/passwd`、`/data/tokens.json`、`..\..\tokens.json`、`plugins/../../../tokens.json`、指向 `/data` 的 `evil` 與 `evil/tokens.json`、指向 `/etc/passwd` 的 `plugins/pw`、指向 tokens.json 的 `logs/tok`、混合合法與不合法路徑（整批拒絕）、空陣列、不存在的檔案。
- 單檔 `server.properties`：原樣檔名，`rcon.password` 與 `management-server-secret` 被遮蔽，`X-Content-SHA256` 與實際內容一致。
- 三個檔案 → zip，路徑正確、遮蔽 3 個值。`plugins` 資料夾 → 67 個檔案，`plugins/pw` 列在 skipped。整個實例（`""`）→ 241 個檔案、185 MB，三個符號連結都被略過，含 `world/level.dat`。
- 無 token／錯誤 token → 401；`..%2F..%2Ftokens.json` → invalid download_id；不存在的 id → 404。
- 把一筆下載的時間改成 25 小時前再重啟 → 被清除。
