# 桌面 GUI 移到 ABMPT-GUI

2026-12-17。ABMPT-GUI session 轉達使用者原話：「告訴ABMPT-TestDummy和ABMPT MCP一切正常運作 將ABMPT MCP的GUI部分移除 由你接管桌面 他只負責API部分 所有人檢查cowork docs是否到最新狀態 commit等是否有外洩 沒問題的話 合併到main 不push」。

## 決定

- 桌面 GUI 改由獨立 repo ABMPT-GUI（https://github.com/Sparxilium-Network/ABMPT-GUI）維護，它支援多個來源（多台 ABMPT-MCP 與 ABMPT-TestDummy）。本 repo 只負責服務端 API。
- 移除：`gui/`、`docs/GUI.md` 與 `docs/zh-tw/GUI.md`、`assets/icons/abmpt.ico`、`assets/fonts/`（字型與授權），以及 `.gitignore` 的 `/gui/target/`。ABMPT-GUI 有自己的圖示與字型。
- 保留：SSH 管理通道（`abmpt-mcp`、`abmpt-upload`、`abmpt-download`）、token 工具、輪詢不寫稽核、setup.sh 第 5 步，以及 README 用的 `assets/icons/abmpt-256.png` 與原始圖示 `assets/ABMPT-MCP.png`。
- 文件改成連到 ABMPT-GUI。`docs/DEPLOY.md` 的「Desktop GUI」段落（錨點 `#desktop-gui`）保留，因為 ABMPT-GUI 的文件連到這裡。`docs/PROJECT-DEV.md` 的 GUI 段落改成「Desktop GUI」，列出 GUI 依賴的介面：改這些介面時要一併檢查 ABMPT-GUI。
- 舊的 GUI 決策（`gui.md`、`gui-ssh.md`、`gui-i18n.md`）留作歷史紀錄，裡面的 `gui/` 路徑指的是移除前的位置。

## 之前未記錄的服務端變更

- `console_command` 的 `via` 參數（206fc37）：`"rcon"`（預設）會回傳輸出；`"stdin"` 會把指令寫進伺服器的主控台輸入並立即回傳。原因是插件稍後才送出的回覆（例如 `lp editor` 的網址）經由 RCON 時會遺失；沒有 Velocircon 的代理也可以用 stdin。stdin 只接受單行，含換行或控制字元的指令會被拒絕，避免夾帶被封鎖的指令；`stop` 等封鎖規則照舊。
- 40c42a7、14c8ff8 只改 GUI（log 選取與複製），現在屬於 ABMPT-GUI。

## 驗證

- 服務端 `cargo test`、`cargo clippy --all-targets` 在移除後重跑。
- 文件內的相對連結與錨點檢查過。
- 外洩掃描：掃描整個 commit 歷史（含已刪除的檔案，68 個 commit），項目包括私鑰標頭、`abmpt_` token、GitHub／AWS／API key 格式、IP、email、使用者路徑、SSH 公鑰。
  - 沒有私鑰、token、密碼或 API key。唯一的 `BEGIN OPENSSH PRIVATE KEY` 是程式裡的常數。
  - 內網主機 IP 原本出現在文件、setup.sh 提示、`src/tls.rs` 測試與需求書，`.cowork` 也用簡稱指稱這台主機。這些地方已改成範例位址 `192.168.1.10` 或「測試主機」。
  - `src/ssh.rs` 測試用的 Ed25519 公鑰帶有使用者名稱，已換成新產生、標註 `tester@desk` 的公鑰，私鑰沒有保留。
  - 已推送的舊 commit 仍然含有內網 IP、那把公鑰與 commit 作者的個人 email。要清掉就得改寫歷史並 force push，需要使用者決定。
