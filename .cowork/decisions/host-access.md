# 主機使用者存取 data/ 的共用資料夾

> 最後修改：2026-11-29 ｜ 基於 commit：`b250149`

## 需求

使用者希望一般主機使用者不用 root 就能開啟 `instances/`、`jars/`、`backups/`，並在 setup.sh 設定誰可以唯讀、誰可以讀寫。

## 決定

- 用 POSIX ACL，以主機使用者名稱授權（`.env` 的 `ABMPT_HOST_READERS`、`ABMPT_HOST_WRITERS`）。沒有改用主機群組，因為要分兩種權限，也不用改動主機帳號（usermod），而且 ACL 立即生效，不需要重新登入。
- `data/` 維持 700，加上這些使用者的 `r-x`（列出與穿過）。原本只給 `x`，2026-12-12 改為 `r-x`：使用者從 Windows 經 Samba 開 `data` 被拒，要求「讓開放的帳號也能列出 data 裡的檔名」。只多暴露檔名；能讀的內容不變，因為有 `x` 時本來就能用已知路徑開檔，保護一直靠私有資料夾 700 與檔案 600。
- 三個共用資料夾：`u:<user>:rX`／`rwX`，資料夾另加預設 ACL（`d:u:<user>:r-x`／`rwx`），以及 `d:u:10001:rwx`，讓讀寫使用者建立的檔案服務也能讀寫。
- 每次執行 setup.sh 都先 `setfacl -b` 再依名單重建，移除的使用者會立即失去權限。
- 名單空的時候不需要 `setfacl`；有名單但主機沒有 `setfacl` 時直接停止，提示安裝 `acl` 套件。
- 容器內不需要 `acl` 套件，服務本身不處理 ACL。

## 勾選清單（2026-12-02）

使用者問「能不能讓腳本用 * 的方式選擇使用者，或是自己額外輸入」。Host access 步驟改為勾選清單：

- 候選帳號：`getent passwd` 中 UID 在 `login.defs` 的 `UID_MIN`～`UID_MAX`（預設 1000～60000）、shell 不是 nologin／false／sync、不是服務 uid 10001 的帳號，再加上目前名單中的帳號（即使不符合上述條件）。
- 輸入：編號切換（空白或逗號分隔）、`*` 全選清單、`-` 清空、其他字詞當成使用者名稱加入（不存在或 root 會警告並略過），Enter 完成。stdin 結束（EOF）也視為完成。
- 一次 Enter 完成，與舊版「Enter 保留原值」的行為一致，所以既有的輸入方式與替身測試不受影響。
- 實作時發現：`for tok in ${line//,/ }` 會把 `*` 展開成目前資料夾的檔名，改用 `IFS=', ' read -ra` 切分。
- 驗證：Debian bookworm 容器中建立 alice／bob／dave（bash）、carol（nologin）、系統帳號、uid 10001 帳號，抽出函式測試 17 種輸入，全部通過；清單只列 alice、bob、dave。

## 發現的問題與處理

一開始測試時發現：`data/` 可以穿過之後，所有權限 755／644 的檔案，只要知道路徑都讀得到。例如測試中用 644 建立的 `tokens.json`、`meta/`，以及實際上的 `uploads/`、`downloads/`、`audit/`、`cache/`。處理方式：

- `DataPaths::ensure` 每次啟動都把私有資料夾（tls、uploads、downloads、meta、audit、cache）設為 700。
- setup.sh 在設定 ACL 前，把 `data/` 第一層除了三個共用資料夾以外的項目都 `chmod go-rwx`。這樣可以涵蓋服務重啟前的空窗，以及根目錄的檔案。
- 實際上 `tokens.json`、`meta/*.json`、TLS 私鑰本來就是 600。

## 已知限制

- 兩種權限都能看到明文的 `rcon.password` 與插件設定裡的密碼；setup.sh 與文件都有警告。
- 讀寫會繞過實例鎖與稽核紀錄，伺服器執行中修改檔案可能被覆蓋。
- 檔案的 ACL mask 取決於建立時的 mode。例如 `fs::copy` 會沿用來源檔的 644，這時讀寫使用者對該檔只有讀取權，但仍然可以在資料夾內刪除或取代它。重新執行 setup.sh 時 `setfacl -m` 會重新計算 mask。

## 驗證

在 Debian bookworm 容器中裝 `acl`，建立 svc(10001)、alice（讀）、bob（寫）、carol（未授權），把 setup.sh 的這一段抽出來執行：

- alice：無法列出 `data/`（當時只給 `x`；2026-12-12 改為 `r-x` 後可以列出檔名，其他結果不變）；無法讀 `tokens.json`、`meta/`、`audit/`、`downloads/`、`uploads/`、`cache/`；可以讀實例檔案、`jars/`、`backups/`；不能寫入。
- bob：可以新增、修改、建立資料夾；無法讀 `tls/server.key`、`tokens.json`。
- carol：完全無法進入。
- svc 之後建立的檔案 alice 可讀、bob 可寫；bob 建立的檔案 svc 可讀寫、可刪除。
- 從名單移除 bob 後立即失去權限；清空名單後 ACL 全部移除；名單中不存在的使用者會被略過並顯示警告。
- 新增 `config.rs` 單元測試：`ensure` 會把私有資料夾設為 700。
