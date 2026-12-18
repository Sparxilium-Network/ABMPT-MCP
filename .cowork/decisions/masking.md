# 設定檔遮蔽：保留並擴大

2026-12-18。Matrix session 回報：`file_read` 讀 `plugins/matrix/config.yml` 時，`geoip.maxmind.license-key` 與 `account-id` 原樣出現在輸出中。原規則只認 `api[-_.]?key`、`private-key`、`access-key`。

## 討論

使用者問：考慮專案的定位（內網測試伺服器，給 AI 開發插件），是不是乾脆不做遮蔽。

- 拿掉的理由：AI 除錯常需要完整設定；靠鍵名猜永遠不完整，可能讓人誤以為有保護；寫回時的還原邏輯會比較單純。
- 保留的理由：測試伺服器上一樣有真的第三方金鑰（MaxMind、Discord bot、資料庫）。內容一進對話紀錄就收不回來。被遮的值仍可寫回，代價小。
- ABMPT 自己的秘密（RCON 密碼、AI token，由 `Redactor` 清除）不在討論範圍內，一律遮。

使用者選擇「保留並擴大」。

## 做法

- `mask::SENSITIVE_KEY_RE` 新增：以 `key`／`keys` 結尾的名稱（`license-key`、`licenseKey`、`secret-key`、`key`）、`account-id`、`webhook`、`cookie`、`license`。原本的 `api-key` 等已被 `key$` 涵蓋。
- 原則：多遮只會讓 AI 看不到某個值，漏遮則會外洩，有疑慮時寧可加入。空值與區段標題（例如 `keys:` 底下是清單）不遮。
- `file_read` 的工具說明與 MCP-TOOLS 註明：只依鍵名判斷、不保證完整，不要把正式環境的金鑰放在測試伺服器上。
- 建議 Matrix 的使用者到 MaxMind 重新產生 license key。

## GUI 不遮蔽

使用者：「遮蔽的部分能不能不要在GUI內生效」。

- GUI 以 setup.sh 管理的管理金鑰經 SSH 連線，設定檔裡的秘密本來就屬於它的使用者，所以 SSH 通道上 `file_read`、`file_edit`、`file_download`、`properties_get` 不遮蔽（`AbmptMcp::mask_secrets` 依是否為管理通道決定）。
- ABMPT 自己的秘密（RCON 密碼、AI token）仍由 `Redactor` 在兩個通道清除：GUI 用不到它們。
- 未遮蔽的下載在 meta 標記 `unmasked`，`GET /download/<id>` 一律回「不存在」。即使 AI 拿到這個 id，也無法經 HTTPS 取得。
- 工具說明（兩個通道共用）仍寫會遮蔽，因為只有 AI 會讀它；差異寫在 MCP-TOOLS。

## 驗證

- 新增單元測試 `masks_key_like_names`：上述名稱都會被遮；`keep-alive`、`monkey-count`、`keys:` 不受影響；遮蔽後原樣寫回可還原。
- GUI 不遮蔽：新增 `unmasked_flag_round_trips_and_defaults_off`（舊 meta 預設為遮蔽），`masks_text_keeps_binary` 加上不遮蔽但仍經 Redactor 的情況。
- `cargo test` 62 項通過，clippy 無警告。
