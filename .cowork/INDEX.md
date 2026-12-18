# .cowork 索引

## 決策（decisions/）

| 檔案 | 摘要 | 關鍵字 |
|------|------|--------|
| `decisions/initial-architecture.md` | 語言 Rust、同埠 HTTP 上傳、自簽 CA TLS、容器內 CLI 管 token、bridge 網路、初始化綁 127.0.0.1、EULA 改由 setup.sh 取得同意 | architecture, rust, tls, token, upload, docker, network, init, eula |
| `decisions/deploy-setup-script.md` | deploy/ 目錄與 setup.sh 參照 GitStatus 的做法、刻意不同之處（.env、BIND_IP、HTTPS 健康檢查）、可選的純 HTTP 模式、Compose 專案名稱固定為 abmpt（orphan 警告與舊容器移轉）、舊映像清理與建置快取、改用 gum 並自動安裝（官方套件／Charm APT／GitHub＋SHA-256）、預設埠 3301／3302 與佔用檢查 | deploy, setup.sh, install, upgrade, env, compose, http, tls, orphan, project name, prune, gum, sha256, port, 3301, 3302 |
| `decisions/host-access.md` | setup.sh 以 POSIX ACL 讓主機使用者唯讀／讀寫 instances、jars、backups；勾選清單選使用者；data 給列出與穿過（r-x，原本只給穿過）、私有資料夾 700、實測結果 | acl, setfacl, permissions, host users, setup.sh, picker |
| `decisions/default-plugins.md` | 建立實例時從 Modrinth 安裝 FreedomChat／LuckPerms、預設 server.properties（離線、和平）、下載失敗照常建立、enforce-secure-profile 鍵名實測 | modrinth, default plugins, freedomchat, luckperms, online-mode, difficulty |
| `decisions/server-properties-api.md` | properties_get/properties_set 的參數清單、強制關閉 query 與管理介面、遮蔽與轉義、26.x 難度只在新世界生效等實測結果 | server.properties, properties, difficulty, validation |
| `decisions/console-colors.md` | GUI 主控台保留顏色：-Dterminal.ansi=true、recent 改存原始行（1000 行）、logs_tail／console_command 的 colors 參數（預設 false）、latest.log 不含 ANSI 的實測、ESC[m 出現在下一行開頭 | console, colors, ansi, terminal.ansi, logs_tail, console_command, gui |
| `decisions/file-delete-upload-url.md` | file_delete（只限 plugins/<插件>/ 內、可刪資料夾、先備份、拒絕符號連結）與 upload_url 一次性上傳網址（5 分鐘、一次、只存雜湊、稽核不記網址）；實測結果 | file_delete, backup, symlink, plugins, upload_url, ticket, one-time url, token, audit |
| `decisions/masking.md` | 設定檔遮蔽的去留討論（保留並擴大）：以 key 結尾的名稱、account-id、webhook、cookie、license 也遮；只依鍵名、不保證完整；GUI（SSH 通道）不遮蔽，只對 AI 遮蔽 | mask, redact, license-key, account-id, webhook, secret, best effort, gui, ssh, unmasked |
| `decisions/file-download.md` | file_download：路徑限制與符號連結處理、單檔原樣／多檔 zip、文字檔遮蔽、24 小時暫存，以及越權實測 | download, zip, fsguard, symlink, mask |
| `decisions/velocity.md` | Velocity 支援（已合併 main）：後端放在代理的 servers/、Velocircon 以環境變數提供 RCON、只支援 modern 轉發、個別開關機、預設插件含 ViaVersion／ViaBackwards、多平台插件 jar 的辨識；實測發現（--nogui、Done 訊息、非同步 RCON、密鑰外洩修正）與端到端測試 | velocity, proxy, backend, velocircon, viaversion, multi-platform jar, modern forwarding, toml |
| `decisions/tui.md` | （已移除）TUI 的連線方式（admin Unix socket、不需 token）、身分 human:tui、輪詢不寫稽核、範圍與實測結果 | tui, ratatui, admin socket, audit |
| `decisions/gui.md` | （GUI 已移到 ABMPT-GUI，見 gui-moved.md；連線部分已由 gui-ssh.md 取代）桌面 GUI 第一版（Slint，獨立 Cargo 專案）：instance_stats、Folia 區域 TPS、RCON 狀態快取 10 秒、GUI 輪詢不寫稽核、樹狀列表、本機 Cargo 輸出目錄（.cargo/ 不進 Git）、設定檔 ~/.config/abmpt-gui、Skia、字型與圖示素材；當時的 HTTPS + token 連線與 DPAPI 已移除 | gui, slint, desktop, stats, tps, audit, rcon cache, target-dir, cargo config, preferences, skia, font, icon, assets |
| `decisions/gui-ssh.md` | （GUI 已移到 ABMPT-GUI）桌面 GUI 改走 SSH（已合併 main）：服務內 russh、只用 ML-KEM、管理金鑰（setup.sh 管理）、TOFU、token 工具只在 SSH 通道、稽核身分 ssh:<註解>；移除 TUI；setup.sh 改 whiptail；無邊框主視窗、設定（後改為主視窗內以標題列分頁切換的設定頁）、中英雙語。之後追加：主控台捲動不再彈跳、常駐並排捲軸；插件上傳／移除／退回與設定檔編輯（abmpt-upload、file_read 說明行修正）；建立／刪除實例、重置世界（不備份、輸入名稱確認）、核心 jar 頁、下載（abmpt-download）、server.properties 表單 | ssh, russh, ml-kem, admin keys, tofu, token tools, whiptail, setup.sh, compose overlay, settings window, i18n, plugin upload, abmpt-upload, config editor, redacted note, world reset, instance create, instance delete, core jar, abmpt-download, server.properties, combobox, settings page, view tabs, log scroll, scroll bar |
| `decisions/gui-i18n.md` | （GUI 已移到 ABMPT-GUI）GUI 翻譯改為 MISF 式 JSON（locales/zh-tw.json、en-us.json）與 `群組.名稱` key、具名參數；Slint global T（get／format）、保留跟隨系統、文字不改；與 MISF 的差異、轉換時的問題與驗證 | i18n, translation, json, locales, misf, slint global, T.get, T.format, named placeholders |
| `decisions/on-demand-downloads.md` | 按需下載：Java 8／11／17／21 從 Adoptium 下載（SHA-256＋內建公鑰驗 GPG 簽章、data/java、依核心版本自動選）、Paper／Folia／Velocity 從 PaperMC Fill v3 下載（預設只取 STABLE、SHA-256）、User-Agent、GUI 下載區與 Java 選單；實測結果 | java, adoptium, temurin, gpg, rpgp, signature, papermc, fill, download, stable, user-agent, core jar, 1.16.5 |
| `decisions/gui-moved.md` | 桌面 GUI 移到獨立 repo ABMPT-GUI：移除 gui/、GUI 文件、圖示 .ico 與字型；保留 SSH 管理通道、token 工具與 DEPLOY 的 #desktop-gui 錨點；補記 console_command 的 via=stdin | gui, abmpt-gui, repo split, removal, desktop-gui anchor, console_command, stdin |
| `decisions/docs-bilingual.md` | 文件改為英文為主、中文放 docs/zh-tw 與 README.zh-TW.md、README 改為置中圖示與語言切換（參照 AdvancedDummy）、錨點與標頭格式、翻譯時修正的過時內容 | docs, readme, english, zh-tw, translation, bilingual, anchors |

## 驗證（verification/）

| 檔案 | 摘要 | 關鍵字 |
|------|------|--------|
| `verification/e2e-local-docker.md` | 本機 Docker 依需求書 11 項驗收的結果、修正的問題、尚未驗證的項目 | e2e, acceptance, docker, folia, luckperms, test |
| `verification/setup-script.md` | setup.sh 替身測試（目前 124 項，含 GUI／SSH 步驟）、tmux 驅動 gum 0.14／2.0 完整流程與自動安裝三種路徑、埠佔用檢查、HTTP 模式的實際容器測試 | setup.sh, test, install, upgrade, http, gum, tmux |
| `verification/leak-scan.md` | 外洩檢查紀錄：GUI 移出時的全歷史掃描、2026-12-18 未推送 commit 與目前檔案的掃描結果（無外洩；作者 email 為既有狀況）、.gitignore 補上本機檔案 | leak, secret, ip, email, gitignore, scan |
| `verification/world-reset.md` | world_reset 實作時發現的 26.x 世界格式與真實容器測試結果 | world, reset, folia, dimensions, test |
