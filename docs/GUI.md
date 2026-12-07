# 桌面 GUI（abmpt-gui）

> 最後修改：2026-12-08 ｜ 基於 commit：`0fb8b49`

`gui/` 是獨立的桌面程式（Rust + [Slint](https://slint.dev)），用來即時查看各實例的狀態，並直接輸入主控台指令。它和 AI 一樣透過 `https://<主機>:3307/mcp` 連線、使用 token，所以可以在任何一台能連到服務的電腦上執行，不需要登入主機。

## 功能

- **實例列表**：狀態燈號、線上玩家、CPU、記憶體、TPS。Velocity 代理以粗體和紫色 `PROXY` 標籤標示，後端縮排在代理下方並以樹狀線相連，各組之間有分隔線。
- **主控台**：即時 log（警告黃色、錯誤紅色，可關閉自動捲動）、輸入主控台指令（Enter 送出），指令輸出另外顯示在下方的「Command results」。Paper 每次 RCON 連線都會寫兩行 `Thread RCON Client … started／shutting down`，服務讀取玩家數與 TPS 時也會產生，預設隱藏（取消勾選「Hide RCON connection lines」即可顯示）。指令透過 `console_command` 執行，限制與 AI 相同（不能用 `stop`／`restart`，Velocity 需要 Velocircon）。
- **狀態**：CPU、記憶體（紅線為 `-Xmx`，java 行程的常駐記憶體通常會超過它）、TPS、線上玩家的趨勢圖（最近 6 分鐘，每 3 秒一點；Paper 為 1 分鐘平均，Folia 為各區域 TPS 的中位數，Velocity 沒有 TPS），以及核心 jar、埠、記憶體設定、Java、執行時間、PID、執行緒數、最後一次結束原因等資訊。
- **插件**：已安裝插件的名稱、版本與檔名。
- **開機／重啟／關機**：重啟與關機會先跳出確認。開機會等到伺服器開完機才回報結果（顯示在下方狀態列）。

頂端列顯示主機的 CPU 數、負載與可用記憶體（容器內讀到的是主機的值）。

CPU、記憶體、TPS 與主機資訊來自服務的 `instance_stats` 工具。服務是加入這個工具之前的版本時，GUI 仍可連線、看列表與 log、輸入指令，但這些數值與趨勢圖會是空的，請先升級服務（見 [DEPLOY.md](DEPLOY.md#升級)）。

## 建置

需要 Rust（stable）。在 Windows 上不需要另外安裝 cmake 或 NASM。

```powershell
cd gui
cargo build --release
```

產生的執行檔在 `gui/target/release/abmpt-gui.exe`（Linux／macOS 沒有 `.exe`），單一檔案，可以直接複製到其他電腦。若有自訂 Cargo 輸出目錄（見 [PROJECT-DEV.md](PROJECT-DEV.md#開發)），執行檔會在該目錄的 `release/` 下。`gui/` 是獨立的 Cargo 專案，服務的 Docker 映像不會編譯它。

## 連線設定

第一次開啟會顯示連線視窗：

| 欄位 | 說明 |
|---|---|
| MCP URL | 例如 `https://192.168.75.206:3307/mcp`。主機名稱必須在服務的 `ABMPT_TLS_SANS` 中（與 AI 相同）。純 HTTP 模式用 `http://`。 |
| Token | 由 `docker exec abmpt abmpt token create <名稱>` 或 `setup.sh` 建立。建議給 GUI 一個獨立的 token（例如 `gui-paul`），稽核紀錄才分得出是誰。 |
| CA certificate | 伺服器 `deploy/ca.crt` 的路徑。指定後**只信任這個 CA**，不使用系統的憑證儲存區；留空則使用系統儲存區（純 HTTP 或已把 CA 加入系統時）。 |
| Remember the token | 預設勾選：連線時把 token 存進設定檔，下次開啟自動連線。Windows 上以 DPAPI 加密，只有同一個 Windows 使用者帳號能解開（檔案複製到別台電腦或別的帳號都無法使用）；其他系統以明文儲存，檔案權限 600。取消勾選則不儲存，每次都要重新輸入。 |

也可以用環境變數 `ABMPT_TOKEN` 提供 token，這時不會寫進設定檔。

## 偏好設定

所有設定存在 `~/.config/abmpt-gui/config.json`（Windows：`%USERPROFILE%\.config\abmpt-gui\config.json`）；環境變數 `ABMPT_GUI_CONFIG` 可以指定其他檔案。內容包括連線設定、token（見上表）、外觀、視窗大小與是否最大化，以及「Follow log」與「Hide RCON connection lines」。

- 上方的 **Preferences…** 可以切換外觀（跟隨系統／淺色／深色），並顯示設定檔位置。
- 每次變更立即寫入。寫入時先寫暫存檔再改名，當機也不會留下寫一半的檔案。
- 設定檔損毀時改名為 `config.json.corrupt` 保留，改用預設值啟動，狀態列會說明。
- 舊版存在 `%APPDATA%\abmpt-gui\config.json`。新版第一次啟動時會自動搬到新位置並刪除舊檔（舊檔可能含 token 明文）。舊版的「Remember the token」設定不沿用：搬移後預設為儲存，下次連線時以加密方式寫入。

## 外觀與建置

- 以 Skia 渲染（Slint `renderer-skia`，文字比 femtovg 清楚），所有平台都使用 Fluent 樣式。
- 介面字型為 Noto Sans TC 可變字重（`assets/fonts/`，SIL OFL 1.1），編譯時內嵌進執行檔；log 與主控台仍用系統的 Consolas。
- 圖示：Windows 執行檔內嵌 `assets/icons/abmpt.ico`，視窗圖示使用 `abmpt-256.png`，執行時不需要另外讀取檔案。
- release 版約 45 MB（字型約 12 MB，其餘多為 Skia）。第一次建置時 `skia-bindings` 會從 GitHub 下載預先編譯的 Skia。

連線失敗時視窗會說明原因：token 被拒絕、憑證不受信任（沒選 `ca.crt`，或用的主機名稱不在 `ABMPT_TLS_SANS`）、連線被拒（服務沒開或埠沒有開放在這個位址）、找不到主機、沒有回應。連線中斷時會回到連線視窗。

## 權限與稽核

- GUI 使用一般 token，權限與 AI 相同（全權）。token 外洩等同 AI 的 token 外洩，處理方式見 [DEPLOY.md](DEPLOY.md)（`abmpt token revoke`）。
- GUI 每 3 秒讀取 `instance_list`、`instance_stats`，以及選取實例的 `logs_tail`。玩家數與 TPS 透過 RCON 取得，服務會把結果保留 10 秒，多個 GUI／TUI 同時開著也不會讓伺服器 log 多出更多 RCON 連線紀錄。這些唯讀輪詢帶有 `X-Abmpt-Client: gui` header，服務不會寫入稽核紀錄（規則與 TUI 相同）。開關機、主控台指令等操作照常記錄，身分是 token 名稱。
- 任何用戶端都能送出這個 header，讓自己的唯讀查詢不被記錄；會改變狀態的操作不受影響。
