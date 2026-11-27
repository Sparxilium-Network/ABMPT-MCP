# server.properties 參數 API

日期：2026-11-27。使用者要求「新增關於 server.properties 適合讓AI控制的參數API」，並貼了一份 server.properties 作參考。

## 決定
- 工具 `properties_get`、`properties_set`。`properties_set` 先驗證整批，有任何錯誤就完全不寫入並列出全部錯誤；寫入前備份；可選 `restart=true`。
- 參數清單（54 個）放在 `src/instance/properties.rs` 的 `SPECS`：型別（bool／整數範圍／列舉／單行文字加檢查）、生效時機（restart／new_world）、說明。
- 新增強制關閉：`enable-query`、`management-server-enabled`。理由：實例共用容器網路，這兩項會額外開埠（query 預設 25565、管理介面），在實例間衝突，且 Docker 沒有發佈。開機時設回 false，file_write／file_edit 也不能改。
- 不在清單中的參數不擋 file_edit（維持既有行為），只是不做驗證。
- 讀出的值經過 `mask::mask_line`：實測 Folia 26.3 會自動產生 `management-server-secret`，第一版在 `other` 中原樣顯示，已修正。`properties_set` 拒絕含 `__ABMPT_REDACTED__` 的值。
- 值依 Java properties 規則轉義（`\:`、`\=`、`\#`、`\!`、`\`），非 ASCII 保留 UTF-8。

## 驗證（真實容器，Folia 26.3）
- 整批錯誤（列舉、範圍、管理參數、強制參數、未知參數）→ 一次列出 5 個錯誤，檔案未改。
- 停機時設定 difficulty、pvp、motd（中文與 `: = #`）、level-type、view-distance → 寫入正確轉義，備份產生。
- file_edit 改 enable-query → 被拒絕。開機後 enable-query、management-server-enabled 為 false。
- 執行中不帶 restart → 提示要重啟；帶 restart=true → 重啟成功。重複設定相同值 → unchanged，不寫檔。
- **發現**：26.x 的 difficulty 存在世界中，server.properties 的值只在新世界套用（重設世界後才變 Hard），因此 effect 標為 new_world。level-type=minecraft:flat 在 world_reset 後生效。26.x 已沒有 pvp 參數（改為遊戲規則）。
