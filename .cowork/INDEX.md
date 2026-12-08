# .cowork 索引

| 檔案 | 摘要 | 關鍵字 |
|------|------|--------|
| `decisions/initial-architecture.md` | 語言 Rust、同埠 HTTP 上傳、自簽 CA TLS、容器內 CLI 管 token、bridge 網路、初始化綁 127.0.0.1、EULA 改由 setup.sh 取得同意 | architecture, rust, tls, token, upload, docker, network, init, eula |
| `decisions/deploy-setup-script.md` | deploy/ 目錄與 setup.sh 參照 GitStatus 的做法、刻意不同之處（.env、BIND_IP、HTTPS 健康檢查）、可選的純 HTTP 模式，以及 Compose 專案名稱固定為 abmpt（orphan 警告與舊容器移轉） | deploy, setup.sh, install, upgrade, env, compose, http, tls, orphan, project name |
| `verification/e2e-local-docker.md` | 本機 Docker 依需求書 11 項驗收的結果、修正的問題、尚未驗證的項目 | e2e, acceptance, docker, folia, luckperms, test |
| `verification/setup-script.md` | setup.sh 替身測試（目前 18 個情境 95 項，含 GUI／SSH 步驟）、expect 驅動 whiptail、HTTP 模式的實際容器測試 | setup.sh, test, install, upgrade, http |
| `verification/world-reset.md` | world_reset 實作時發現的 26.x 世界格式與真實容器測試結果 | world, reset, folia, dimensions, test |
| `decisions/gui-ssh.md` | 桌面 GUI 改走 SSH（分支 feat/gui-ssh）：服務內 russh、只用 ML-KEM、Ed25519／P-384／P-521 管理金鑰（setup.sh 管理）、TOFU、token 工具只在 SSH 通道、稽核身分 ssh:<註解>；移除 TUI；setup.sh 改 whiptail 並新增第 5 步、.env 第 4 版、compose 疊加檔；無邊框主視窗、獨立設定視窗、中英雙語；GUI 上傳／移除／退回插件與編輯設定檔（abmpt-upload 子系統、file_read 說明行修正）；GUI 建立／刪除實例、重置世界（不備份、輸入名稱確認）、核心 jar 頁、下載檔案（abmpt-download 子系統）、server.properties 表單；實測發現與驗證 | ssh, russh, ml-kem, admin keys, tofu, fingerprint, token tools, whiptail, setup.sh, compose overlay, settings window, i18n, translation, frameless, plugin upload, abmpt-upload, config editor, redacted note, world reset, instance create, instance delete, core jar, abmpt-download, file download, server.properties, combobox |
| `decisions/gui.md` | （連線部分已由 gui-ssh.md 取代）桌面 GUI（Slint，獨立 Cargo 專案）：HTTPS + token 連線、只信任指定 CA、instance_stats、GUI 輪詢不寫稽核（X-Abmpt-Client header）、RCON 狀態快取 10 秒、Folia 區域 TPS、實測結果、本機 Cargo 輸出目錄（.cargo/ 不進 Git）、樹狀列表、設定檔 ~/.config/abmpt-gui 與 DPAPI 加密 token、Skia、字型與圖示素材；已合併 main | gui, slint, desktop, stats, tps, audit, rcon cache, target-dir, cargo config, preferences, dpapi, token, skia, font, icon, assets |
| `decisions/tui.md` | （已移除）TUI 的連線方式（admin Unix socket、不需 token）、身分 human:tui、輪詢不寫稽核、範圍與實測結果 | tui, ratatui, admin socket, audit |
| `decisions/file-download.md` | file_download：路徑限制與符號連結處理、單檔原樣／多檔 zip、文字檔遮蔽、24 小時暫存，以及越權實測 | download, zip, fsguard, symlink, mask |
| `decisions/default-plugins.md` | 建立實例時從 Modrinth 安裝 FreedomChat／LuckPerms、預設 server.properties（離線、和平）、下載失敗照常建立、enforce-secure-profile 鍵名實測 | modrinth, default plugins, freedomchat, luckperms, online-mode, difficulty |
| `decisions/server-properties-api.md` | properties_get/properties_set 的參數清單、強制關閉 query 與管理介面、遮蔽與轉義、26.x 難度只在新世界生效等實測結果 | server.properties, properties, difficulty, validation |
| `decisions/host-access.md` | setup.sh 以 POSIX ACL 讓主機使用者唯讀／讀寫 instances、jars、backups；勾選清單選使用者；data 只給穿過權限、私有資料夾 700、實測結果 | acl, setfacl, permissions, host users, setup.sh, picker |
| `decisions/velocity.md` | Velocity 支援（已合併 main）：後端放在代理的 servers/、Velocircon 以環境變數提供 RCON、只支援 modern 轉發、個別開關機、預設插件含 ViaVersion／ViaBackwards、多平台插件 jar 的辨識；實測發現（--nogui、Done 訊息、非同步 RCON、密鑰外洩修正）與端到端測試 | velocity, proxy, backend, velocircon, viaversion, multi-platform jar, modern forwarding, toml |
