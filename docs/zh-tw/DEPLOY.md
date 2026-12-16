# 部署與維運

> 最後修改：2026-12-17 ｜ 基於 commit：`14c8ff8`

[English](../DEPLOY.md) ｜ 繁體中文

## 前置需求

- Linux 主機，已安裝 Docker Engine 與 Compose plugin。
- 防火牆對區網開放 TCP 3301（MCP，可在 setup.sh 改）與 TCP 65000–65100（遊戲埠）。啟用桌面 GUI 時另外開放 TCP 3302（SSH，可在 setup.sh 改）。RCON 只在容器內使用，不需要也不應開放。
- 容器需要能連外網：Paper／Folia 第一次開機時會下載 Mojang 伺服器檔。

## 安裝

```sh
git clone <repo> abmpt
cd abmpt/deploy
sudo ./setup.sh
```

腳本不是用 root 執行時，會自動改用 sudo 重新執行。腳本的提示與訊息都是英文。在終端機中執行時，提問使用 [gum](https://github.com/charmbracelet/gum) 直接畫在說明文字下方（不是全螢幕）：方向鍵移動、`x` 勾選（gum 0.14 也可以用空白鍵）、Enter 確認、Ctrl+C 中止；回答後選項會收起，留下一行結果，整個過程可以往上捲動查看。沒有 gum 時會先自動安裝，見下方[設定畫面（gum）](#設定畫面gum)。輸入不是終端機、gum 安裝失敗，或設定 `ABMPT_SETUP_PLAIN=1` 時，改用逐行文字提問。步驟如下：

1. **Minecraft EULA**：說明本程式建立的每一台實例都會**自動接受 [EULA](https://aka.ms/MinecraftEULA)**，必須選「I agree」（文字模式輸入 `yes`）才會繼續。同意的時間與帳號會記錄在 `.env`。
2. **網路**：
   - 選擇埠要發佈在哪個主機位址。預設是偵測到的區網 IP。
   - 輸入 MCP 埠（預設 3301）。埠號不能落在遊戲埠範圍，也不能和 SSH 埠相同；已經被其他程式或容器佔用時會說明是誰佔用，並要求重新輸入。
   - 選擇連線方式：HTTPS（預設，自簽 CA）或純 HTTP（見下方[純 HTTP 模式](#純-http-模式)）。選純 HTTP 時要再確認一次。
   - 輸入主機名稱，也就是 AI 用戶端連線時使用的 IP 或主機名稱。用其他名稱連線會被拒絕；HTTPS 模式下也是憑證上的名稱。`localhost` 與 `127.0.0.1` 會自動加入。
3. **開機自動啟動**：若 Docker 服務還沒有設為開機啟動，會詢問是否執行 `systemctl enable docker`。
4. **主機存取權限**：從清單勾選哪些主機使用者可以不用 root 開啟 `instances/`、`jars/`、`backups/`，分成唯讀與讀寫兩種，見下方[主機使用者存取](#主機使用者存取)。
5. **桌面 GUI（SSH）**：是否允許桌面 GUI 透過 SSH 連線（預設否）。選是時輸入 SSH 埠（預設 3302，同樣會檢查是否被佔用），再從清單勾選管理金鑰，見下方[桌面 GUI](#桌面-gui)。選否或沒有勾選任何金鑰時，這個功能不啟用，埠也不開。
6. **擁有者與權限**：`data/` 改為 uid 10001 所有、權限 700，再依第 4 步設定 ACL。

接著腳本會建置並啟動容器，等待 `/healthz` 就緒，把 CA 憑證複製到 `deploy/ca.crt`（只有 HTTPS 模式），啟用 GUI 時印出 SSH 伺服器指紋（`server fingerprint SHA256:…`，GUI 第一次連線時要比對），最後可以直接為各個 AI 建立 token。每建立一個 token，腳本會印出可以直接貼上的 MCP 設定，例如貼進 Claude Code `.mcp.json` 的 `mcpServers`：

```json
"abmpt": {
  "type": "http",
  "url": "https://192.168.75.206:3301/mcp",
  "headers": {
    "Authorization": "Bearer abmpt_…"
  }
}
```

網址依設定產生：HTTPS 或 HTTP 依連線方式，主機是主機名稱清單中第一個不是 `localhost`／`127.0.0.1` 的名稱。`Authorization` 的值必須以 `Bearer ` 開頭。這段設定含有 token 明文，存放的檔案不要加入版本控制；也可以改用環境變數，見 [CLIENT-SETUP.md](CLIENT-SETUP.md)。

腳本可以重複執行：按 Enter 會保留原本的值，同時重新修正權限。

### 設定畫面（gum）

第一次在終端機執行 `sudo ./setup.sh`（不是 `upgrade`）而主機沒有 `gum` 時，腳本會先安裝：

1. 系統套件庫有 gum（Debian 13 以後）：直接 `apt-get install gum`。
2. 套件庫沒有（例如 Debian 12）：詢問是否加入 Charm 的 APT 套件庫（預設是）。
   - 回答是：依 gum README 的做法，把 `https://repo.charm.sh/apt/gpg.key` 存成 `/etc/apt/keyrings/charm.gpg`，加入 `/etc/apt/sources.list.d/charm.list`（`signed-by` 指向該金鑰），再 `apt-get install gum`。缺少 `curl`、`gnupg`、`ca-certificates` 時一併安裝。之後 gum 會隨 `apt upgrade` 更新。
   - 回答否：從 GitHub 下載固定版本（腳本中的 `GUM_VERSION`，目前 2.0.2）的 Linux x86_64 或 arm64 壓縮檔，比對腳本內寫死的 SHA-256，相符才安裝到 `/usr/local/bin/gum`；不符時什麼都不裝。需要 `curl`。
3. 沒有 apt 的系統直接走 GitHub 下載。

安裝失敗時顯示警告並改用文字提問，設定照常進行。不想安裝 gum 時用 `sudo ABMPT_SETUP_PLAIN=1 ./setup.sh`。`upgrade` 不提問，不會安裝 gum。

> **對外連線（都是 HTTPS，只在呼叫相關工具時發生）：**
> - Modrinth 預設插件（Velocity 代理為 Velocircon、ViaVersion、ViaBackwards 與 LuckPerms）：`api.modrinth.com`、`cdn.modrinth.com`。連不上時實例仍會建立，只是不會安裝預設插件。
> - PaperMC 核心 jar（`core_jar_download`、GUI「從 PaperMC 下載」）：`fill.papermc.io`、`fill-data.papermc.io`。
> - Paper 伺服器第一次開機時，Paperclip 會向 Mojang 下載原版伺服器 jar 再套用修補（例如 1.16.5 從 `launcher.mojang.com`），結果快取在實例的 `cache/`。這是 Paper 本身的行為，不經過 ABMPT。
> - Java 8／11／17／21（第一次用到時）：`api.adoptium.net`、`github.com`、`release-assets.githubusercontent.com`。下載會驗證 Adoptium 的 GPG 簽章。連不上時，需要這些 Java 的實例無法建立或改版本。
> - 請求的 User-Agent 是 `ABMPT-MCP/<版本> (https://github.com/Sparxilium-Network/ABMPT-MCP)`（PaperMC 要求附上聯絡網址）。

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
- 檢查 MCP 埠、SSH 埠（啟用 GUI 時）與遊戲埠是否被其他程式或容器佔用；被佔用時停止並說明，不會停掉正在執行的服務
- 重新建置並重啟容器
- 服務通過健康檢查後，刪除 ABMPT 自己的舊映像（見下方「舊映像與建置快取」）
- 列出磁碟用量，並詢問是否清除建置快取（`upgrade` 不讀輸入時一律不清）

> **預設埠變更（`.env` 格式 5）：** MCP 埠從 3307 改為 3301，SSH 埠從 3308 改為 3302。舊版安裝升級時會一起改：MCP 一律改成 3301；SSH 埠只有還是舊預設 3308 時才改，自訂過的不動。升級後所有 AI 用戶端的網址要改成 `:3301`，桌面 GUI 的連線設定改成 3302，防火牆規則也要跟著改。腳本升級時會顯示提醒。

在已安裝的主機上直接執行 `sudo ./setup.sh` 時，第一個問題可以選 Upgrade 或 Setup（修改設定）。

重啟容器時，所有伺服器會先正常存檔關機；設為自動啟動的實例之後會再依序開機。

### 舊映像與建置快取

- 服務映像帶有標籤 `io.abmpt.app=abmpt`（`Dockerfile`）。每次重新建置（Upgrade 或 Setup 最後的啟動）且服務通過健康檢查後，`setup.sh` 執行 `docker image prune -f --filter label=io.abmpt.app=abmpt`，只刪除帶這個標籤、已沒有名稱的舊 ABMPT 映像，不影響主機上其他映像。
- 加上標籤之前建置的舊映像沒有這個標籤，不會被自動刪除；可以用 `docker image ls -f dangling=true` 查看後自行刪除。
- 最後會列出 ABMPT 映像大小、`data/` 大小，以及 Docker 建置快取的總量（`docker system df`）。建置快取無法依標籤篩選，清除會連主機上**其他專案**的快取一起清掉，所以只有在提示時輸入 `y` 才執行 `docker builder prune -f`；預設不清除。ABMPT 每次升級都會整個重新編譯，保留快取對它的升級速度幫助不大。

> **Compose 專案名稱：** `docker-compose.yml` 固定使用專案名稱 `abmpt`。舊版沒有指定，Compose 會用資料夾名稱 `deploy`；主機上其他同樣放在 `deploy/` 的專案（例如 GitStatus）就會被當成同一個專案，出現 `Found orphan containers (abmpt)` 警告，對方執行 `--remove-orphans` 時還會刪掉 ABMPT 的容器，兩邊也共用 `deploy_default` 網路。從舊版升級時，`setup.sh` 會先正常停止並移除舊容器（伺服器照常存檔，`data/` 不受影響），再以新的專案名稱建立；舊的 `deploy_default` 網路沒有其他容器使用時一併移除。如果主機上有別的資料夾建立的同名容器 `abmpt`，腳本會停止並說明，不會動它。

## 設定（`deploy/.env`）

`setup.sh` 會從 `.env.example` 建立 `.env`。這個檔案不含機密，也可以手動修改，改完執行 `sudo ./setup.sh upgrade` 讓設定生效。

| 變數 | 預設 | 說明 |
|---|---|---|
| `ABMPT_CONFIG_VERSION` | `5` | 檔案格式版本，由 setup.sh 管理 |
| `ABMPT_BIND_IP` | `0.0.0.0` | 發佈 MCP 埠與遊戲埠的主機位址 |
| `ABMPT_MCP_PORT` | `3301` | MCP 埠。容器內也聽同一個埠，服務說明中的網址才會正確 |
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
| `ABMPT_SSH` | `off` | `on`＝讓桌面 GUI 透過 SSH 連線。由 setup.sh 第 5 步設定 |
| `ABMPT_SSH_PORT` | `3302` | GUI 的 SSH 埠，發佈在 `ABMPT_BIND_IP` 上 |
| `COMPOSE_FILE` | `docker-compose.yml` | 啟用 GUI 時為 `docker-compose.yml:docker-compose.ssh.yml`，後者才會發佈 SSH 埠。由 setup.sh 管理 |
| `COMPOSE_PATH_SEPARATOR` | `:` | `COMPOSE_FILE` 的分隔字元，固定為 `:` |

遊戲埠範圍固定為 65000–65100（同時寫在 `docker-compose.yml` 與映像檔中）。

## 桌面 GUI

桌面 GUI（[ABMPT-GUI](https://github.com/Sparxilium-Network/ABMPT-GUI)，獨立 repo）在自己的電腦上執行，查看各實例的狀態與趨勢圖、log，輸入主控台指令，並管理 AI 的 token。它透過 SSH 連到服務（只用來傳送 MCP，不提供 shell），建置與使用方式見該 repo。

- **啟用**：`sudo ./setup.sh` 選 Setup，在第 5 步選是。預設不啟用；不啟用時 SSH 埠不會開。
- **管理金鑰**：清單列出主機上 root 與可登入使用者的 `~/.ssh/authorized_keys`（及 `authorized_keys2`）中支援的金鑰，以及目前已允許的金鑰（預設勾選），也可以貼上其他公鑰。勾選的金鑰寫入 `data/ssh/admin_keys`（600）。只接受 Ed25519 與 ECDSA P-384／P-521；RSA、DSA、P-256 會列在「Not listed」並說明原因。`authorized_keys` 裡金鑰前的選項（如 `from=`）不會套用，腳本會提醒。**管理金鑰只能在 setup.sh 修改**，GUI 不能新增或刪除。
- **權限**：持有管理金鑰的人對服務有完全的權限（和 AI 的 token 相同），另外可以建立與撤銷 token。
- **加密**：金鑰交換只用 ML-KEM 混合演算法（`mlkem768x25519-sha256`），加密只用 `chacha20-poly1305` 與 `aes256-gcm`，只接受公鑰登入，3 次失敗即斷線，最多 8 條連線，閒置 15 分鐘斷線。不支援這些演算法的 SSH 用戶端無法連線。
- **主機金鑰**：服務第一次以 SSH 啟動時產生 `data/ssh/host_ed25519`。setup.sh 結束時印出它的指紋，GUI 第一次連線時顯示同一個指紋讓使用者比對（TOFU）；之後指紋改變，GUI 會警告並拒絕連線。刪除 `data/ssh/host_ed25519` 會產生新的主機金鑰，所有 GUI 都要重新信任。
- **稽核**：GUI 的操作以 `ssh:<金鑰註解>` 記錄（沒有註解時用指紋前段）。每 3 秒的唯讀輪詢（實例列表、狀態、log）不記錄。
- **埠**：SSH 埠發佈在 `ABMPT_BIND_IP` 上；Docker 發佈的埠同樣會略過 ufw／firewalld。

## token 管理

```sh
docker exec abmpt abmpt token create claude   # 建立，明文只印一次
docker exec abmpt abmpt token list
docker exec abmpt abmpt token revoke claude   # 立即生效，不影響其他 token
```

伺服器只保存 token 的 SHA-256 雜湊（`data/tokens.json`）。要換發 token 時，先 revoke 再 create。桌面 GUI 的設定頁（AI token）也可以列出、建立、撤銷 token；AI 透過 HTTPS 連線時沒有這些工具。

## TLS 憑證

服務第一次啟動時，會在 `data/tls/` 產生下列檔案：

- `ca.crt`／`ca.key`：本地 CA，有效 20 年。`ca.key` 不要外流。
- `server.crt`／`server.key`：伺服器憑證，涵蓋 `ABMPT_TLS_SANS`。修改名稱清單或接近到期時，會自動重新簽發；CA 不變，所以用戶端不需要重新設定。

`setup.sh` 會把 `ca.crt` 複製到 `deploy/ca.crt`。這是公開資訊，權限為 644，請發給各台 AI 用戶端。也可以用 `docker exec abmpt abmpt ca` 印出內容。用戶端的設定方式見 [CLIENT-SETUP.md](CLIENT-SETUP.md)。

## 純 HTTP 模式

`ABMPT_TLS=off` 時，服務改用 `http://<主機>:3301`，不產生也不使用任何憑證，用戶端不需要信任 CA。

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
| `java/<版本>/` | 從 Adoptium 下載的 Java（解壓後 Java 11 約 126 MB），`abmpt-java.json` 記錄版本、SHA-256 與下載者。沒有實例使用時可以刪除，需要時會再下載 |
| `tokens.json` | token 的雜湊 |
| `tls/` | CA 與伺服器憑證 |
| `ssh/` | 桌面 GUI 用：`admin_keys`（管理金鑰，setup.sh 寫入）與 `host_ed25519`（SSH 主機金鑰） |

## 主機使用者存取

`data/` 權限是 700，預設只有 root 和容器使用者（uid 10001）能開。要讓一般主機使用者直接瀏覽實例資料夾，在 `sudo ./setup.sh` 選 Setup，在 Host access 步驟選擇；或修改 `.env` 的 `ABMPT_HOST_READERS`、`ABMPT_HOST_WRITERS`（逗號分隔）後執行 `sudo ./setup.sh upgrade`。

Host access 步驟會分別列出唯讀與讀寫的勾選清單。gum 畫面以方向鍵移動、`x` 勾選、Ctrl+A 全選，之後可以再輸入清單外的帳號（逗號分隔）。文字模式時清單如下，`[*]` 表示已選：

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
- `data/` 本身給這些使用者「列出與穿過」（r-x）權限，所以檔案總管（例如 Windows 透過 Samba）可以點進去。裡面所有項目的名稱都看得到，但 `tokens.json`、`tls/`、`ssh/`、`meta/`、`uploads/`、`downloads/`、`audit/`、`cache/`、`java/` 維持只有容器使用者能開。服務每次啟動時也會把這些資料夾重設為 700。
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
