# 桌面 GUI（abmpt-gui）

> 最後修改：2026-12-08 ｜ 基於 commit：`3515e15`

`gui/` 是獨立的桌面程式（Rust + [Slint](https://slint.dev)），用來即時查看各實例的狀態、直接輸入主控台指令，並管理 AI 的 token。它透過 SSH 以管理金鑰連到服務，可以在任何一台能連到服務的電腦上執行，不需要登入主機。介面有繁體中文與英文。

## 啟用（伺服器端）

預設不啟用。在主機上執行 `sudo ./setup.sh`，選 Setup，在第 5 步「Desktop GUI (SSH)」選是：

1. 輸入 SSH 埠（預設 3308，發佈在 `ABMPT_BIND_IP` 上）。
2. 從清單勾選管理金鑰：列出主機上 root 與可登入使用者 `authorized_keys` 中的金鑰，也可以貼上其他公鑰。只接受 **Ed25519** 與 **ECDSA P-384／P-521**。
3. 腳本結束時印出伺服器指紋 `server fingerprint SHA256:…`，記下來，GUI 第一次連線時要比對。

管理金鑰只能在 setup.sh 修改。細節（金鑰清單、加密演算法、主機金鑰）見 [DEPLOY.md](DEPLOY.md#桌面-gui)。

## 建置

需要 Rust（stable）。在 Windows 上不需要另外安裝 cmake 或 NASM。

```powershell
cd gui
cargo build --release
```

產生的執行檔在 `gui/target/release/abmpt-gui.exe`（Linux／macOS 沒有 `.exe`），單一檔案，可以直接複製到其他電腦。若有自訂 Cargo 輸出目錄（見 [PROJECT-DEV.md](PROJECT-DEV.md#開發)），執行檔會在該目錄的 `release/` 下。`gui/` 是獨立的 Cargo 專案，服務的 Docker 映像不會編譯它。

## 主視窗

主視窗沒有系統外框：標題列左上角是**設定**按鈕（齒輪），中間可以拖曳移動、連按兩下放大，右邊是最小化、放大／還原、關閉；四邊與四角可以拖曳調整大小。標題列右側顯示主機的 CPU 數、負載與可用記憶體（容器內讀到的是主機的值）。主視窗不顯示連線狀態，請到設定視窗查看。

- **實例列表**：狀態燈號、線上玩家、CPU、記憶體、TPS。Velocity 代理以粗體和紫色 `PROXY` 標籤標示，後端縮排在代理下方並以樹狀線相連，各組之間有分隔線。
- **主控台**：即時 log（警告黃色、錯誤紅色，可關閉自動捲動）、輸入主控台指令（Enter 送出），指令輸出另外顯示在下方。Paper 每次 RCON 連線都會寫兩行 `Thread RCON Client … started／shutting down`，服務讀取玩家數與 TPS 時也會產生，預設隱藏（取消勾選「隱藏 RCON 連線訊息」即可顯示）。指令透過 `console_command` 執行，限制與 AI 相同（不能用 `stop`／`restart`，Velocity 需要 Velocircon）。
- **狀態**：CPU、記憶體（紅線為 `-Xmx`，java 行程的常駐記憶體通常會超過它）、TPS、線上玩家的趨勢圖（最近 6 分鐘，每 3 秒一點；Paper 為 1 分鐘平均，Folia 為各區域 TPS 的中位數，Velocity 沒有 TPS），以及核心 jar、埠、記憶體設定、Java、執行時間、PID、執行緒數、最後一次結束原因等資訊。
- **插件**：已安裝插件的名稱、版本與檔名。
- **啟動／重新啟動／停止**：重新啟動與停止會先跳出確認。啟動會等到伺服器開完機才回報結果（顯示在下方狀態列）。

CPU、記憶體、TPS 與主機資訊來自服務的 `instance_stats` 工具。

## 設定視窗

按左上角的齒輪開啟。它是獨立的視窗，可以移動、調整大小，和主視窗同時使用；關閉主視窗時一起關閉。

### 連線

| 欄位 | 說明 |
|---|---|
| 位址 | 服務主機的 IP 或主機名稱，例如 `192.168.1.10`。 |
| SSH 連接埠 | setup.sh 設定的埠，預設 3308。 |
| 私鑰 | 下拉清單列出 `~/.ssh`（Windows：`%USERPROFILE%\.ssh`）中的 OpenSSH 私鑰，顯示類型、註解與指紋；也可以按「瀏覽…」選其他檔案，或直接輸入路徑。不支援的金鑰會標示出來。 |
| 密語 | 只有加密的私鑰需要。**不會儲存**，每次啟動都要重新輸入。 |
| 主機金鑰 | 這個位址與埠已信任的伺服器指紋。「忘記」會刪除它，下次連線重新詢問。 |

按「連線」後：

- **第一次連到這個位址與埠**：顯示伺服器的指紋。與 setup.sh 印出的 `server fingerprint` 比對，**完全相同才按「信任並連線」**。指紋存在設定檔，之後自動比對。
- **指紋改變**：以紅字警告並顯示舊與新的指紋，不會自動連線。只有在伺服器上刪除過 `data/ssh/`（例如重新安裝）時才會這樣；否則可能有人在攔截連線。確定原因後才按「信任新金鑰」。
- **其他錯誤**：金鑰被拒（沒有在 setup.sh 加入）、需要密語、密語錯誤、不是 OpenSSH 私鑰、金鑰類型不支援、連線被拒（GUI 沒啟用或埠沒開在這個位址）、找不到主機、沒有回應，都會在這一頁說明。連線中斷時也會在這裡顯示原因。

連線成功後顯示「已連線到 主機:埠，身分 ssh:<金鑰註解>」，身分就是稽核紀錄中的名稱。

啟動時，如果位址、私鑰（不需要密語）與已信任的指紋都有，會自動連線；否則自動開啟設定視窗。

### AI token

連線後可以列出、建立、撤銷 AI 用的 token（與主機上的 `abmpt token` 指令相同）。

- 建立時輸入名稱（1–32 個 `a-z`、`0-9`、`_`、`-`），畫面會顯示 token 與可以直接貼進 `.mcp.json` 的 MCP 設定，各有「複製」按鈕。**token 只顯示這一次**，按「完成」或中斷連線後就無法再看到；伺服器只存雜湊。
- 撤銷前要再按一次確認，使用該 token 的 AI 會立即失效。
- 這些工具只在 GUI 的 SSH 連線上提供，AI 透過 HTTPS 連線時沒有，所以 AI 不能自己建立 token。

### 偏好設定

- **外觀**：跟隨系統、淺色、深色。
- **字型**：Noto Sans TC、Noto Sans TC（粗體）、系統字型。
- **語言**：跟隨系統（系統語言為中文時用繁體中文，其他用英文）、繁體中文、English。

變更立即套用並儲存。

### 關於

版本、設定檔位置與授權。

## 設定檔

所有設定存在 `~/.config/abmpt-gui/config.json`（Windows：`%USERPROFILE%\.config\abmpt-gui\config.json`）；環境變數 `ABMPT_GUI_CONFIG` 可以指定其他檔案。內容包括位址、埠、私鑰路徑、已信任的指紋、外觀、字型、語言、兩個視窗的大小，以及「跟隨日誌」與「隱藏 RCON 連線訊息」。**不含任何秘密**：私鑰只存路徑，密語不存。

- 每次變更立即寫入。寫入時先寫暫存檔再改名，當機也不會留下寫一半的檔案。
- 設定檔損毀時改名為 `config.json.corrupt` 保留，改用預設值啟動，狀態列會說明。
- 更舊的版本存在 `%APPDATA%\abmpt-gui\config.json`，第一次啟動時會搬到新位置。
- 舊版（HTTPS + token）的 `url`、`token`、`token_protected` 等欄位讀取時忽略，下次儲存時就會從檔案中消失。改用 SSH 後要重新設定位址與私鑰。

## 外觀與建置

- 以 Skia 渲染（Slint `renderer-skia`，文字比 femtovg 清楚），所有平台都使用 Fluent 樣式。
- 介面字型為 Noto Sans TC 可變字重（`assets/fonts/`，SIL OFL 1.1），編譯時內嵌進執行檔；log 與主控台用系統的 Consolas。
- 圖示：Windows 執行檔內嵌 `assets/icons/abmpt.ico`，視窗與標題列圖示使用 `abmpt-256.png`，執行時不需要另外讀取檔案。
- 翻譯：介面文字在 `gui/lang/zh_TW/LC_MESSAGES/abmpt-gui.po`，編譯時內嵌；程式產生的訊息在 `gui/src/i18n.rs`。
- release 版約 45 MB（字型約 12 MB，其餘多為 Skia）。第一次建置時 `skia-bindings` 會從 GitHub 下載預先編譯的 Skia。

## 權限與稽核

- 持有管理金鑰就對服務有完全的權限，另外可以建立與撤銷 token。私鑰請設密語或妥善保管；金鑰外洩時在 setup.sh 第 5 步取消勾選。
- GUI 每 3 秒讀取 `instance_list`、`instance_stats`，以及選取實例的 `logs_tail`。玩家數與 TPS 透過 RCON 取得，服務會把結果保留 10 秒，多個 GUI 同時開著也不會讓伺服器 log 多出更多 RCON 連線紀錄。這些唯讀輪詢不寫入稽核紀錄；開關機、主控台指令、token 操作照常記錄，身分是 `ssh:<金鑰註解>`。
