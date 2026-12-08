# 部署目錄與 setup.sh

日期：2026-11-20。使用者指示「安裝腳本可以參照 https://github.com/Sparxilium-Network/GitStatus」（其 `deploy/setup.sh`、`deploy/docker-compose.yml`）。

## 沿用的做法
- 部署檔放在 `deploy/`（compose 的 build context 為 `..`），資料放在 `deploy/data/`。
- 不是 root 時用 `exec sudo -- bash "$SCRIPT"` 重新執行；`SERVICE_UID=10001`；輸出函式 `bold/ok/warn/fail`、`ask_yes`。
- 模式：無參數（新安裝 → setup；已安裝 → 選單 1) Upgrade 2) Setup），以及 `upgrade`（不詢問、不執行 git pull）。
- 設定檔從範本建立並帶版本號（`ABMPT_CONFIG_VERSION`），以 while/case 迴圈升級，版本比腳本新時拒絕執行。
- 統一修正擁有者與權限，啟動後輪詢健康檢查 90 秒，失敗時印出 `compose logs --tail=40` 並以 exit 1 結束。
- 可重複執行，按 Enter 保留原值。

## 與參考不同之處與理由
- 設定檔是 `deploy/.env` 而不是 `config/config.conf`：compose 只會從 `.env` 讀取 `${ABMPT_BIND_IP}` 這類插值，並透過 `env_file` 傳給容器。檔案不含機密，權限 644。
- 參考專案綁 `127.0.0.1`（透過 tunnel 對外）；本服務需求是對區網開放，因此改用 `ABMPT_BIND_IP`，預設為偵測到的區網 IP，並在腳本與文件中說明 Docker 發佈的埠會略過 ufw。
- 健康檢查走 HTTPS：`curl --cacert data/tls/ca.crt --resolve localhost:3307:<bind>`，用 SNI localhost 驗證（SAN 一定包含 localhost／127.0.0.1，腳本會自動補上）。
- 額外步驟：EULA 同意（第 1 步，只在尚未同意時詢問）、`systemctl enable docker`（驗收第 10 項需要）、啟動後把 `ca.crt` 複製到 `deploy/ca.crt`（`data/` 為 700，一般使用者讀不到）、在 setup 模式中建立 token（明文只顯示一次）。
- 重啟策略維持 `restart: always`（需求要求開機自動啟動），不設 `mem_limit`（需求為不設限）。

## Compose 專案名稱（2026-12-06）
使用者在同一台主機部署 GitStatus 時出現 `WARN Found orphan containers (abmpt) for this project.`。原因：兩個專案的 compose 檔都放在 `deploy/`，都沒有設 `name:`，Compose 以資料夾名稱 `deploy` 當專案名稱，容器標籤 `com.docker.compose.project=deploy` 相同。風險：對方 `--remove-orphans` 會刪除 ABMPT 容器；`down` 會想刪除共用的 `deploy_default` 網路；兩個容器在同一個網路，對方可以連到 ABMPT 容器內的 3307 與 RCON 埠。
決定（使用者同意）：compose 檔加上 `name: abmpt`。舊容器名稱固定為 `abmpt`，改名後 `compose up` 會因名稱衝突失敗（以真實 Docker 確認），所以 `setup.sh` 在啟動前執行 `migrate_project`：容器的專案標籤不是 `abmpt` 且 `working_dir` 標籤是本資料夾時，`docker stop -t 180`（與 stop_grace_period 相同，伺服器正常存檔）後 `docker rm`，再嘗試 `docker network rm <舊專案>_default`（有其他容器使用時會失敗，忽略）。`working_dir` 不是本資料夾時停止並說明，不動別人的容器。
驗證：替身測試新增 3 個情境（同資料夾舊專案會移轉且先移除再 compose up、他處同名容器被拒絕、已是 abmpt 不動作），共 69 項全部通過；以 busybox 在真實 Docker 確認標籤格式、改名後的衝突錯誤、移轉後可正常建立。未在 .206 實際升級。

## 純 HTTP 模式（2026-11-20）
使用者問「CA 功能是否可以改為可選」，提供三個方案（關閉 TLS、自備憑證、兩者都做）後，使用者選擇「新增純HTTP模式」。
- `ABMPT_TLS=on|off`，預設 on。off 時不產生憑證，啟動時印出警告；`abmpt ca` 會回報錯誤。
- `ABMPT_TLS_SANS` 在 HTTP 模式下仍作為 MCP 的 Host 白名單（防 DNS rebinding），因此 setup.sh 把提示改稱「主機名稱」，變數名不改以免破壞既有 `.env`。
- `.env` 格式升到第 2 版，升級步驟為補上 `ABMPT_TLS=on`，既有安裝維持 HTTPS。
- setup.sh 選擇 HTTP 時需要再確認一次（預設 N）；HTTP 模式的健康檢查用 `curl -H "Host: localhost" http://<bind>:3307/healthz`，不複製 ca.crt，並移除舊的 `deploy/ca.crt`。

## whiptail 畫面與 GUI（SSH）步驟（2026-12-08）
使用者要求整個 setup.sh 改成方向鍵、空白鍵、Enter 操作的 console UI，並在最後詢問是否啟用桌面 GUI（SSH）。改用 whiptail（沒有時退回文字提問），步驟變成 6 步，`.env` 升到第 4 版，SSH port 以疊加檔 `docker-compose.ssh.yml` 經 `COMPOSE_FILE` 發佈。細節見 `gui-ssh.md`。

## 改用 gum（2026-12-08，分支 `feat/setup-gum`）
使用者問「TUI有沒有更簡潔 類似GIT STATUS的管理UI 同時有現成LIB可用的」。比較 gum、fzf、smenu、dialog 並附上實際畫面後，使用者決定「使用GUM」、whiptail「移除」，以及「沒裝GUM就先自動裝」。安裝方式依使用者指示：
- 官方套件庫有 gum（Debian 13 的 0.14.4）：一律 `apt-get install gum`。
- 沒有（Debian 12）：先問要不要透過 APT 安裝；是 → gum README 的 Charm APT 套件庫（`/etc/apt/keyrings/charm.gpg` + `signed-by`）；否 → 下載 GitHub 固定版本並驗證 SHA-256。
- 版本與雜湊取自 GitHub release v2.0.2 的 `checksums.txt`（x86_64 `d842e06d…`、arm64 `8ebf8b54…`），寫死在腳本中；升級 gum 版本要同時更新兩個雜湊。

做法：
- 包裝函式介面不變（`ask_yes`、`ask_text`、`choose`、`checklist`、`show`），內部改呼叫 `gum confirm`、`gum input`、`gum choose`、`gum choose --no-limit`；說明文字以 `say` 印到 stderr（`$(choose …)` 只取答案）。`show` 兩種模式都直接印出；原本 whiptail 才用的錯誤訊息框改成 `warn`。移除 `wt`、`tui_size`、`fit_list`、`BACKTITLE` 與 `clear`。
- gum 回答後會清掉選項，`ask_yes` 與 `checklist` 另印一行結果（`choose`、`ask_text` 的呼叫端本來就印 OK 行）。
- gum 的 `--selected` 以逗號分隔，金鑰註解可能有逗號：顯示時把逗號換成外觀相同的 U+201A，答案依位置對回原值。
- 綁定位址選單只顯示說明，因此說明改為含 IP（whiptail 原本另有標籤欄）。
- 結束代碼：`gum confirm` 1 為否、130（Ctrl+C）中止；其他提問非 0 一律中止。gum 0.14 的 Esc 不會結束 choose／confirm，2.0 會回 1，因此只把 Ctrl+C 寫進說明。
- 建置快取詢問與 token 區段仍強制文字模式（使用者要求輸入 y；token 名稱逐行輸入、明文留在畫面上）。

## 預設埠改為 3301／3302，埠可自訂並檢查佔用（2026-12-08，分支 `feat/default-ports`）
緣起：使用者在 .206 選 Setup 後 `compose up` 失敗：`Bind for 0.0.0.0:3308 failed: port is already allocated`，另一個容器在所有介面佔用 3308（ABMPT 只綁 `192.168.75.206:3308`，但 `0.0.0.0` 涵蓋該位址）。舊容器已被 `--force-recreate` 移除，服務停擺。使用者指示「預設port改為mcp3301 ssh3302」，並決定：
- 既有安裝一起改成 3301／3302（不保留 3307）；SSH 只在仍是舊預設 3308 時改，自訂值不動。
- MCP 埠可自訂，MCP／SSH 輸入時與啟動前都檢查佔用。
- 需求書 `mcp-server-requirements.md` 的 3307 一併改成 3301。

做法：
- `.env` 格式 5：新增 `ABMPT_MCP_PORT=3301`；升級步驟 4→5 寫入 3301、把 SSH 3308 改成 3302，並以 `warn` 提醒更新 AI 用戶端網址與 GUI 連線設定。
- compose 以 `ABMPT_LISTEN: 0.0.0.0:${ABMPT_MCP_PORT}`、SSH 疊加檔以 `ABMPT_SSH_LISTEN` 讓容器內也聽同一個埠（1:1 發佈）。服務說明中的上傳／下載網址改用 `cfg.listen.port()`，不再寫死 3307。Dockerfile 與 Rust 預設改成 3301／3302；GUI 預設 SSH 埠改成 3302（已存的連線設定不變）。
- `port_holder LO HI BIND`：先查 `docker ps` 其他容器的 `:PORT->`（Docker 停用 userland proxy 時 ss 看不到），再查 `ss -ltnpH`；監聽位址是 BIND、`0.0.0.0`、`*`、`[::]`，或 BIND 為 `0.0.0.0` 時才算衝突。`docker port abmpt` 目前發佈的埠不算（重建時會先釋放）。
- `ask_port`：第 2 步 MCP 埠、第 5 步 SSH 埠；範圍 1–65535、不在遊戲埠、MCP 與 SSH 不同、未被佔用。
- `check_ports`：`migrate_project` 與 `compose up` 之前檢查 MCP、SSH（開啟時）與遊戲埠，佔用就 `fail` 並說明「The service was not touched」，避免這次舊容器被移除後才失敗的情形。
