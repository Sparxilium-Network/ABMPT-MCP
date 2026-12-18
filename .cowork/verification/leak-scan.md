# 外洩檢查紀錄

## 2026-12-17（GUI 移出時）
詳見 `decisions/gui-moved.md`：掃描全部 68 個 commit。
- 目前檔案中的內網 IP 與 paul@desk 測試金鑰已換成佔位值。
- 已推送的舊歷史仍有這些內容，而且作者 email 是個人信箱；repo 是公開的，沒有改寫歷史。

## 2026-12-18
使用者：「你跟他都去檢查有沒有外洩 然後整理cowork docs」（ABMPT 與 ABMPT-GUI 各自檢查）。

範圍：尚未推送的 7 個 commit（b104fff～cd28cd3）的 diff 與 commit 訊息，以及目前追蹤中的檔案。

掃描項目：
- 內網 IP（192.168／10.／172.16–31）
- email
- Windows 使用者路徑
- 私鑰標頭
- ABMPT token 格式
- ssh 公鑰
- 本機 JDK 路徑
- scratchpad 路徑
- `.cowork-internal`

結果：
- 沒有外洩。唯一命中的是測試裡的假密碼 `hunter2`（遮蔽測試資料），以及 `192.168.1.10` 佔位值。
- 這 7 個 commit 的作者 email 和以前一樣是個人信箱。這是既有狀況，已告知使用者，沒有改寫。
- 未追蹤的 `.idea/`、`reference-only/`（第三方測試 jar）、`pid.txt`、`gui/`（GUI 移出後留下的建置輸出）沒有被忽略，可能被誤加進 commit。已加入 `.gitignore`，也一併加入 `/.cowork-internal/`。

整理：
- `.cowork/INDEX.md` 與實際檔案一一對應。
- 筆記中提到的分支都已合併。
- docs 的內部連結與錨點都有效。
- PROJECT-DEV 的標頭在 cd28cd3 修改時沒有更新，已改為正確的 base commit。
