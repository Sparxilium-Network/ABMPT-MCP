# 建立實例時的預設插件與預設設定

> 最後修改：2026-11-27 ｜ 基於 commit：`4c16034`

使用者要求：建立實例時依版本自動安裝 FreedomChat 與 LuckPerms（可選擇不裝；Velocity 代理的預設插件不同，見 `velocity.md`），並預設 online-mode=false、enforce-secure-profiles=false、difficulty（使用者選 peaceful）。

## 決定
- `instance_create` 新增 `default_plugins`：不填＝全部、`[]`＝不裝、子集合＝只裝列出的；未知名稱直接報錯、不建立實例。
- 版本偵測：讀核心 jar 的 `META-INF/versions.list`（`<sha>\t26.3\t26.3/folia-26.3.jar`），得出 loader（folia／paper）與遊戲版本。`version.json` 沒有平台資訊所以不用。
- Modrinth 查詢：`/v2/project/<slug>/version?loaders=["folia"]&game_versions=["26.3"]`，正式版優先，取 primary 檔案。
- 安全：只接受 `https://cdn.modrinth.com/` 下載網址、檔名白名單字元、上限 64 MB、核對 sha512、確認插件平台符合核心（Paper／Folia 為 Bukkit/Paper 插件，Velocity 為 `velocity-plugin.json`）。User-Agent 只寫 `ABMPT-MCP/<版本>`。
- 快取：`data/cache/modrinth/<sha512>/<檔名>`。仍需查 API，所以離線時不會用快取（可日後改進）。
- 下載在取得 registry lock 之前進行，避免網路慢時擋住其他建立／刪除；檔案在建立資料夾時才複製進去，實例註冊前就已就位。
- 下載失敗（使用者選擇）：實例照常建立，`default_plugins[].error` 說明，`note` 提示。
- HTTP 用 reqwest 0.12（rustls、webpki-roots、不帶 provider，沿用 serve 安裝的 ring）。Cargo.lock 沒有引入 aws-lc。
- 預設 properties 只在建立時寫入，不強制；放在 `instance::DEFAULT_PROPS`。

## 實測（Folia 26.3，真實容器）
- 預設建立：FreedomChat 1.7.10、LuckPerms 5.5.71 安裝成功，開機後 `plugins` 顯示兩者，`difficulty` 回報 Peaceful，0 錯誤。
- `default_plugins: []` → 空；`["LuckPerms"]` → 只裝 LuckPerms（大小寫不敏感）；`["essentials"]` → 報錯。
- 把 api.modrinth.com 指到不通的位址 → 實例建立成功、兩個插件都回報 connection refused。
- **發現**：使用者寫的 `enforce-secure-profiles`（複數）不是正確鍵名。第一版照寫後，伺服器另外補上 `enforce-secure-profile=true`，設定無效。26.3 實際鍵名是 `enforce-secure-profile`（與 properties API 的清單一致），已改正並重新驗證為 false。
