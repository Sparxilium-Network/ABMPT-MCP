# 部署與維運

> 最後修改：2026-12-08 ｜ 基於 commit：`f95fe91`

## 前置需求

- Linux 主機，已安裝 Docker Engine 與 Compose plugin。
- 防火牆對區網開放 TCP 3307（MCP）與 TCP 65000–65100（遊戲埠）。RCON 只在容器內使用，不需要也不應開放。
- 容器需要能連外網：Paper／Folia 第一次開機時會下載 Mojang 伺服器檔。

## 安裝

```sh
git clone <repo> abmpt
cd abmpt/deploy
sudo ./setup.sh
```

腳本不是用 root 執行時，會自動改用 sudo 重新執行。腳本的提示與訊息都是英文。步驟如下：

1. **Minecraft EULA**：說明本程式建立的每一台實例都會**自動接受 [EULA](https://aka.ms/MinecraftEULA)**，必須輸入 `yes` 同意才會繼續。同意的時間與帳號會記錄在 `.env`。
2. **網路**：
   - 選擇埠要發佈在哪個主機位址。預設是偵測到的區網 IP。
   - 選擇連線方式：HTTPS（預設，自簽 CA）或純 HTTP（見下方[純 HTTP 模式](#純-http-模式)）。選純 HTTP 時要再確認一次。
   - 輸入主機名稱，也就是 AI 用戶端連線時使用的 IP 或主機名稱。用其他名稱連線會被拒絕；HTTPS 模式下也是憑證上的名稱。`localhost` 與 `127.0.0.1` 會自動加入。
3. **開機自動啟動**：若 Docker 服務還沒有設為開機啟動，會詢問是否執行 `systemctl enable docker`。
4. **主機存取權限**：從清單勾選哪些主機使用者可以不用 root 開啟 `instances/`、`jars/`、`backups/`，分成唯讀與讀寫兩種，見下方[主機使用者存取](#主機使用者存取)。
5. **擁有者與權限**：`data/` 改為 uid 10001 所有、權限 700，再依第 4 步設定 ACL。

接著腳本會建置並啟動容器，等待 `/healthz` 就緒，把 CA 憑證複製到 `deploy/ca.crt`（只有 HTTPS 模式），最後可以直接為各個 AI 建立 token。每建立一個 token，腳本會印出可以直接貼上的 MCP 設定，例如貼進 Claude Code `.mcp.json` 的 `mcpServers`：

```json
"abmpt": {
  "type": "http",
  "url": "https://192.168.75.206:3307/mcp",
  "headers": {
    "Authorization": "Bearer abmpt_…"
  }
}
```

網址依設定產生：HTTPS 或 HTTP 依連線方式，主機是主機名稱清單中第一個不是 `localhost`／`127.0.0.1` 的名稱。`Authorization` 的值必須以 `Bearer ` 開頭。這段設定含有 token 明文，存放的檔案不要加入版本控制；也可以改用環境變數，見 [CLIENT-SETUP.md](CLIENT-SETUP.md)。

腳本可以重複執行：按 Enter 會保留原本的值，同時重新修正權限。

> **對外連線：** 建立實例時預設會從 Modrinth 下載插件（Velocity 代理為 Velocircon、ViaVersion、ViaBackwards 與 LuckPerms），容器需要能連到 `api.modrinth.com` 與 `cdn.modrinth.com`（HTTPS）。連不上時實例仍會建立，只是不會安裝預設插件。

> **Docker 發佈的埠會略過 ufw／firewalld。** 綁定 `0.0.0.0` 時，所有網路介面都能連到這兩組埠。建議只綁定區網 IP。

## 升級

```sh
cd abmpt
git pull
cd deploy
sudo ./setup.sh upgrade
```

`upgrade` 模式不會詢問任何問題，會依序：

- 保留所有設定
- 將 `.env` 升級到新版格式（若有需要）
- 修正權限
- 重新建置並重啟容器

在已安裝的主機上直接執行 `sudo ./setup.sh` 時，第一個問題可以選 Upgrade 或 Setup（修改設定）。

重啟容器時，所有伺服器會先正常存檔關機；設為自動啟動的實例之後會再依序開機。

> **Compose 專案名稱：** `docker-compose.yml` 固定使用專案名稱 `abmpt`。舊版沒有指定，Compose 會用資料夾名稱 `deploy`；主機上其他同樣放在 `deploy/` 的專案（例如 GitStatus）就會被當成同一個專案，出現 `Found orphan containers (abmpt)` 警告，對方執行 `--remove-orphans` 時還會刪掉 ABMPT 的容器，兩邊也共用 `deploy_default` 網路。從舊版升級時，`setup.sh` 會先正常停止並移除舊容器（伺服器照常存檔，`data/` 不受影響），再以新的專案名稱建立；舊的 `deploy_default` 網路沒有其他容器使用時一併移除。如果主機上有別的資料夾建立的同名容器 `abmpt`，腳本會停止並說明，不會動它。

## 設定（`deploy/.env`）

`setup.sh` 會從 `.env.example` 建立 `.env`。這個檔案不含機密，也可以手動修改，改完執行 `sudo ./setup.sh upgrade` 讓設定生效。

| 變數 | 預設 | 說明 |
|---|---|---|
| `ABMPT_CONFIG_VERSION` | `3` | 檔案格式版本，由 setup.sh 管理 |
| `ABMPT_BIND_IP` | `0.0.0.0` | 發佈 3307 與遊戲埠的主機位址 |
| `ABMPT_TLS` | `on` | `on`＝HTTPS（自簽 CA）；`off`＝純 HTTP，未加密 |
| `ABMPT_TLS_SANS` | `localhost,127.0.0.1` | 允許連線使用的 IP／主機名稱；HTTPS 模式下也寫進伺服器憑證 |
| `ABMPT_EULA_ACCEPTED` | `false` | 操作者已同意 EULA。不是 `true` 時，建立實例會被拒絕 |
| `ABMPT_EULA_ACCEPTED_AT` | | 同意的時間與帳號 |
| `ABMPT_HOST_READERS` | | 可以唯讀開啟 `instances/`、`jars/`、`backups/` 的主機使用者，逗號分隔。只有 setup.sh 使用 |
| `ABMPT_HOST_WRITERS` | | 可以讀寫這三個資料夾的主機使用者，逗號分隔。同時出現在兩份名單時算讀寫。只有 setup.sh 使用 |
| `ABMPT_BOOT_TIMEOUT_SECS` | `600` | 開機逾時秒數 |
| `ABMPT_STOP_TIMEOUT_SECS` | `90` | 正常關機的等待秒數，逾時才強制結束。必須小於 compose 的 `stop_grace_period`（3 分鐘） |
| `ABMPT_AUTOSTART_DELAY_SECS` | `5` | 自動啟動時，各實例之間的間隔 |
| `ABMPT_MAX_UPLOAD_MB` | `512` | 單一上傳檔案的大小上限 |

遊戲埠範圍固定為 65000–65100（同時寫在 `docker-compose.yml` 與映像檔中）。

## 終端機介面（TUI）

```sh
docker exec -it abmpt abmpt tui
```

在主機上執行，用終端機查看與操作實例（介面為英文）：

- 左側是實例列表，每 2 秒更新狀態、線上人數與遊戲埠。Velocity 代理以粗體和紫色 `PROXY` 標籤標示，它的後端縮排在下方並以樹狀線連到代理，各組之間有分隔線。
- 分頁：Log（可依等級篩選）、插件、主控台、資訊、最近一次操作的完整結果。
- 操作：開機 `s`、關機 `x`、重啟 `r`、初始化 `i`、主控台指令 `c`、插件移除／退回（`X`／`R`，按 `y` 確認）、重設世界 `W`、刪除實例 `D`（後兩者要輸入實例名稱確認）。按 `?` 看完整按鍵說明。
- 建立實例、上傳插件、修改設定檔不在 TUI 裡，請透過 AI 或 curl。

TUI 透過容器內的 `data/admin.sock`（權限 600）連線到服務，不需要 token：只有能 `docker exec` 進容器的人才能使用。它呼叫的是和 AI 相同的 MCP 工具，所以實例鎖、開機排隊、機密遮蔽都一樣適用；AI 正在操作某個實例時，TUI 的操作會收到「誰正在做什麼」的錯誤，反之亦然。TUI 的操作在稽核紀錄中的身分是 `human:tui`；它每 2 秒的唯讀查詢（實例列表、log、插件列表、資訊）不會寫入稽核紀錄。

## 桌面 GUI

除了主機上的 TUI，也可以在自己的電腦上執行桌面 GUI（`gui/`），透過 `https://<主機>:3307/mcp` 與 token 連線，查看狀態與趨勢圖、輸入主控台指令。建置與連線設定見 [GUI.md](GUI.md)。建議為 GUI 另外建立 token（例如 `abmpt token create gui-paul`）。GUI 的 CPU／記憶體／TPS 需要服務提供 `instance_stats` 工具，舊版服務請先依上方「升級」更新。

## token 管理

```sh
docker exec abmpt abmpt token create claude   # 建立，明文只印一次
docker exec abmpt abmpt token list
docker exec abmpt abmpt token revoke claude   # 立即生效，不影響其他 token
```

伺服器只保存 token 的 SHA-256 雜湊（`data/tokens.json`）。要換發 token 時，先 revoke 再 create。

## TLS 憑證

服務第一次啟動時，會在 `data/tls/` 產生下列檔案：

- `ca.crt`／`ca.key`：本地 CA，有效 20 年。`ca.key` 不要外流。
- `server.crt`／`server.key`：伺服器憑證，涵蓋 `ABMPT_TLS_SANS`。修改名稱清單或接近到期時，會自動重新簽發；CA 不變，所以用戶端不需要重新設定。

`setup.sh` 會把 `ca.crt` 複製到 `deploy/ca.crt`。這是公開資訊，權限為 644，請發給各台 AI 用戶端。也可以用 `docker exec abmpt abmpt ca` 印出內容。用戶端的設定方式見 [CLIENT-SETUP.md](CLIENT-SETUP.md)。

## 純 HTTP 模式

`ABMPT_TLS=off` 時，服務改用 `http://<主機>:3307`，不產生也不使用任何憑證，用戶端不需要信任 CA。

> **代價：** token、上傳的 jar、讀寫的設定檔內容（包括 AI 寫入的資料庫密碼）都以明文在網路上傳送。同一網段的人可以側錄 token，拿到之後就能完全控制測試伺服器。只應在受信任的開發用網路中使用。

- 服務啟動時會在 log 印出警告。
- 主機名稱清單（`ABMPT_TLS_SANS`）仍然有效：用不在清單內的名稱連線會被拒絕（HTTP 403）。
- 從 HTTPS 切到 HTTP 時，`data/tls/` 會保留；之後切回 HTTPS 會沿用同一個 CA，用戶端不需要重新設定。
- 切換方式：重新執行 `sudo ./setup.sh` 並選 Setup，或修改 `.env` 後執行 `sudo ./setup.sh upgrade`。

## 資料目錄（`deploy/data/`）

所有狀態都放在這個目錄，備份或搬家時複製整個目錄即可。

| 路徑 | 內容 |
|---|---|
| `instances/<name>/` | 各實例的伺服器資料夾（世界、插件、設定、log） |
| `instances/<代理>/servers/<name>/` | Velocity 代理的後端伺服器。代理資料夾裡另有 `velocity.toml` 與 `forwarding.secret`（modern 轉發密鑰） |
| `meta/<name>.json` | 實例設定，含 RCON 密碼（權限 600） |
| `jars/` | 伺服器核心 jar |
| `uploads/` | 暫存的上傳檔，24 小時後清除 |
| `downloads/` | `file_download` 準備好的下載檔，24 小時後清除 |
| `backups/<name>/` | 設定檔與插件的舊版本備份。刪除實例時一併刪除 |
| `audit/audit.jsonl` | 稽核紀錄 |
| `cache/modrinth/` | 從 Modrinth 下載的預設插件快取（以 sha512 分資料夾），可以隨時刪除 |
| `tokens.json` | token 的雜湊 |
| `tls/` | CA 與伺服器憑證 |
| `admin.sock` | TUI 使用的 Unix socket（服務執行時才存在） |

## 主機使用者存取

`data/` 權限是 700，預設只有 root 和容器使用者（uid 10001）能開。要讓一般主機使用者直接瀏覽實例資料夾，在 `sudo ./setup.sh` 選 Setup，在 Host access 步驟選擇；或修改 `.env` 的 `ABMPT_HOST_READERS`、`ABMPT_HOST_WRITERS`（逗號分隔）後執行 `sudo ./setup.sh upgrade`。

Host access 步驟會分別列出唯讀與讀寫的勾選清單，`[*]` 表示已選：

```
  Readers:
     1) [*] alice
     2) [ ] bob
  Numbers to toggle, * = all, - = none, or user names to add (Enter = done):
```

- 輸入編號切換勾選，可以一次輸入多個（例如 `1 3`）。
- `*` 全選清單上的使用者，`-` 全部取消。
- 輸入使用者名稱可以加入清單外的帳號，例如沒有登入 shell 的帳號。不存在的帳號和 root 會被拒絕。
- 直接按 Enter 完成。
- 清單列出主機上可以登入的一般帳號（UID 在 `/etc/login.defs` 的 `UID_MIN`～`UID_MAX` 之間、shell 不是 `nologin`／`false`），以及目前名單中的帳號。

| 權限 | 可以做的事 |
|---|---|
| 唯讀 | 瀏覽與複製 `instances/`、`jars/`、`backups/` 裡的檔案 |
| 讀寫 | 另外可以修改、新增、刪除這三個資料夾裡的檔案 |

做法與限制：

- 使用 POSIX ACL，主機需要安裝 `acl` 套件（`setfacl`），檔案系統要支援 ACL（ext4、xfs 預設支援）。名單是空的時候不需要。
- `data/` 本身只給這些使用者「穿過」（x）權限，不能列出內容。`tokens.json`、`tls/`、`meta/`、`uploads/`、`downloads/`、`audit/`、`cache/` 維持只有容器使用者能開。服務每次啟動時也會把這些資料夾重設為 700。
- 三個資料夾設有預設 ACL，伺服器之後產生的檔案（世界、log、新實例）也會自動套用。讀寫使用者建立的檔案，服務一樣能讀寫。
- 每次執行 setup.sh（包含 `upgrade`）都會清掉這三個資料夾的 ACL 再依名單重建，從名單移除的使用者會立即失去權限。
- **兩種權限都看得到明文秘密值**：`server.properties` 的 `rcon.password`、插件設定裡的資料庫密碼等。只加入信任的使用者。
- **讀寫會繞過服務的鎖與稽核紀錄。** 伺服器執行中直接修改檔案，可能被伺服器覆蓋，或讓世界損毀。修改前先關閉該實例；可以的話優先透過 MCP 工具修改。

## 搬到其他主機

1. 在舊主機的 `deploy/` 中執行 `docker compose down`，等所有伺服器存檔關機。
2. 把整個專案目錄（含 `deploy/data/` 與 `deploy/.env`）複製到新主機，並保留檔案擁有者，例如使用 `sudo rsync -a`。
3. 在新主機執行 `sudo ./setup.sh`，選 Setup，更新綁定位址與主機名稱。新主機上的使用者名稱不同時，也要更新 Host access 的名單（ACL 會依名單重建，不需要用 `rsync -A` 保留）。

## 稽核紀錄

`data/audit/audit.jsonl` 每一行是一筆 JSON，欄位如下：

- `ts`：時間
- `agent`：依 token 分辨的 AI
- `instance`：操作的實例
- `action`：做了什麼
- `detail`：參數摘要
- `ok`：是否成功
- `result`：結果摘要

紀錄中不會出現 token、RCON 密碼，或寫入設定檔的內容。
